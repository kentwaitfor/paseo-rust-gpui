//! The tabs together with their pages.

use std::collections::BTreeMap;

use paseo_browser_link::{
    Area, Ask, Buffer, CaptureId, Copied, Cursor, PageAsk, PageId, PageTell, Place, ScriptId, Tell,
    View,
};
use serde_json::Value;

use crate::address::Address;
use crate::browser::{Browser, BrowserId};
use crate::browsers::Browsers;
use crate::engine::{Engine, Pictures, Told};
use crate::icons::Icons;
use crate::menu;
use crate::picking::Selection;
use crate::viewport::Viewport;
use crate::windows::Windows;
use crate::wish::{UnusedKey, Wish};

/// Whether the program with the pages is there.
pub enum Running {
    /// It starts with the first page.
    NotYet,
    Yes(Box<dyn Engine>),
    No(Trouble),
}

/// Why there are no pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The program is not on this machine.
    Missing,
    /// The system does not let it confine its pages, so it does not run.
    NoSandbox,
    /// It has stopped.
    Gone,
}

/// What a message changed.
pub enum Heard {
    Nothing,
    /// A tab, which has to be kept and drawn again.
    Tab(BrowserId),
    /// The program, and with it all pages.
    Program,
    Drawing(BrowserId, Drawing),
    /// A page asked for another tab.
    WantsTab {
        from: BrowserId,
        address: Address,
    },
    /// A page opened a window that stays connected with it.
    Window {
        from: BrowserId,
        id: BrowserId,
        place: Place,
    },
    /// A page wants to see again a window that it opened.
    ToFront(BrowserId),
    /// A page asks something of the window that it is in.
    Wants(BrowserId, Wish),
    /// What a script gave, or why it did not.
    Ran(ScriptId, Result<Value, String>),
    /// A picture of an element, as a PNG in base64.
    Captured(CaptureId, Option<String>),
    /// A page put this on the clipboard.
    Copied(Copied),
}

/// What concerns only the place where a page is drawn.
pub enum Drawing {
    /// Memory for its pictures. It replaces the one from before.
    Pictures(Box<dyn Pictures>),
    /// This one is ready. [`Pages::ask`] tells the page when it was read.
    Picture(Buffer),
    Cursor(Cursor),
    /// Where the letters are that an input method changes.
    Letters(Vec<Area>),
}

struct Page {
    id: PageId,
    view: View,
    state: State,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Shown,
    /// Paseo shows nothing where a page failed, and Chromium would show its own words.
    Failed,
    /// The program could not open it, or has lost it.
    Lost,
}

/// All browser tabs, and the pages of those that were shown.
pub struct Pages {
    browsers: Browsers,
    windows: Windows,
    icons: Icons,
    running: Running,
    pages: BTreeMap<BrowserId, Page>,
    /// How many pages there were. No number comes twice, also not after another start.
    count: u32,
}

const CRASHED: &str = "This page crashed. Refresh it to load it again.";
const FAILED: &str = "Failed to load page";

impl Pages {
    pub fn new(browsers: Browsers, icons: Icons) -> Self {
        Self {
            browsers,
            windows: Windows::default(),
            icons,
            running: Running::NotYet,
            pages: BTreeMap::new(),
            count: 0,
        }
    }

    pub fn browsers(&self) -> &Browsers {
        &self.browsers
    }

    /// What is known of a tab, or of a window that a page opened.
    pub fn get(&self, id: &BrowserId) -> Option<&Browser> {
        self.browsers.get(id).or_else(|| self.windows.get(id))
    }

    /// Whether it is a window of a page, and not a tab.
    pub fn is_window(&self, id: &BrowserId) -> bool {
        self.windows.has(id)
    }

    pub fn icons(&self) -> &Icons {
        &self.icons
    }

    /// The picture of the page in a tab, as a PNG in base64.
    pub fn icon(&self, id: &BrowserId) -> Option<&str> {
        self.icons.get(self.browsers.get(id)?.icon.as_deref()?)
    }

    pub fn trouble(&self) -> Option<Trouble> {
        match self.running {
            Running::No(trouble) => Some(trouble),
            Running::NotYet | Running::Yes(_) => None,
        }
    }

    /// Whether somebody has to start the program before a page can be shown.
    pub fn has_to_start(&self) -> bool {
        matches!(self.running, Running::NotYet)
    }

    /// Without the pages from before, if there were any.
    pub fn runs(&mut self, running: Running) {
        self.pages.clear();
        self.windows.clear();
        self.running = running;
    }

    pub fn add(&mut self, browser: Browser) {
        self.browsers.add(browser);
    }

    /// The tab or the window of a page is closed for good, and the windows that it opened go with it.
    pub fn remove(&mut self, id: &BrowserId) {
        self.close(id);
        self.browsers.remove(id);
        self.icons.forget(&self.browsers);
    }

    fn close(&mut self, id: &BrowserId) {
        let windows = self.windows.take_with(id);
        for id in windows.iter().chain([id]) {
            self.ask(id, PageAsk::Close);
            self.pages.remove(id);
        }
    }

    /// Asks something of all pages at once.
    pub fn ask_program(&mut self, ask: &Ask) {
        if let Running::Yes(engine) = &mut self.running {
            engine.ask(ask);
        }
    }

    /// Whether there is something to see of its page.
    pub fn is_shown(&self, id: &BrowserId) -> bool {
        self.pages
            .get(id)
            .is_some_and(|page| page.state == State::Shown)
    }

    /// The tab is on the screen, with this much room for its page. The first time opens the page, and it goes on when
    /// the tab is hidden. Gives whether the tab changed.
    pub fn show(&mut self, id: &BrowserId, view: View) -> bool {
        match self.pages.get_mut(id) {
            Some(page) if page.view == view => false,
            Some(page) => {
                page.view = view;
                self.ask(id, PageAsk::Resize { view });
                false
            }
            None => self.open(id, view),
        }
    }

    fn open(&mut self, id: &BrowserId, view: View) -> bool {
        let (Running::Yes(engine), Some(browser)) = (&mut self.running, self.browsers.get_mut(id))
        else {
            return false;
        };
        let refused = browser.address.refused();
        let address = match &refused {
            Some(why) => {
                browser.is_loading = false;
                browser.error = Some(why.to_string());
                Address::blank()
            }
            None => browser.address.clone(),
        };
        self.count += 1;
        let page = PageId(self.count);
        engine.ask(&Ask::Open {
            page,
            address: address.as_str().into(),
            view,
        });
        let state = State::Shown;
        self.pages.insert(
            id.clone(),
            Page {
                id: page,
                view,
                state,
            },
        );
        refused.is_some()
    }

    /// Does nothing if there is no page.
    pub fn ask(&mut self, id: &BrowserId, ask: PageAsk) {
        if let (Running::Yes(engine), Some(page)) = (&mut self.running, self.pages.get(id)) {
            engine.ask(&Ask::Page { page: page.id, ask });
        }
    }

    /// Asks for a picture of an element. Gives whether there will be one, or [`Heard::Captured`] without.
    pub fn capture(&mut self, id: &BrowserId, picture: CaptureId, of: &Selection) -> bool {
        let shown = self.pages.get(id).filter(|page| page.state == State::Shown);
        let area = shown.and_then(|page| of.in_view(page.view));
        if let Some(area) = area {
            self.ask(id, PageAsk::Capture { id: picture, area });
        }
        area.is_some()
    }

    /// Somebody typed where the tab goes.
    pub fn go(&mut self, id: &BrowserId, typed: &str) {
        let has_page = self.has_page(id);
        let Some(browser) = self.browsers.get_mut(id) else {
            return;
        };
        if typed.trim().is_empty() {
            return;
        }
        let address = Address::meant_by(typed);
        if let Some(why) = address.refused() {
            browser.is_loading = false;
            browser.error = Some(why.to_string());
            return;
        }
        browser.goes_to(address.clone());
        browser.is_loading = has_page;
        self.load(
            id,
            PageAsk::Load {
                address: address.as_str().into(),
            },
        );
    }

    /// The button beside the address. A page that still loads is stopped.
    pub fn refresh(&mut self, id: &BrowserId) {
        let Some(browser) = self.browsers.get_mut(id) else {
            return;
        };
        if browser.is_loading {
            browser.is_loading = false;
            self.ask(id, PageAsk::Stop);
        } else {
            self.load(id, PageAsk::Reload { anew: false });
        }
    }

    pub fn reload_all(&mut self, id: &BrowserId) {
        self.load(id, PageAsk::Reload { anew: true });
    }

    /// Opens the page again if it was lost.
    fn load(&mut self, id: &BrowserId, ask: PageAsk) {
        match self.pages.get(id) {
            Some(Page {
                state: State::Lost,
                view,
                ..
            }) => {
                let view = *view;
                self.open(id, view);
            }
            _ => self.ask(id, ask),
        }
    }

    pub fn resize(&mut self, id: &BrowserId, viewport: Viewport) {
        if let Some(browser) = self.browsers.get_mut(id) {
            browser.viewport = viewport;
        }
    }

    fn has_page(&self, id: &BrowserId) -> bool {
        matches!(self.running, Running::Yes(_)) && self.pages.contains_key(id)
    }

    pub fn hear(&mut self, told: Told) -> Heard {
        let (page, tell) = match told {
            Told::Pictures(page, pictures) => {
                return match self.tab_of(page) {
                    Some(id) => Heard::Drawing(id, Drawing::Pictures(pictures)),
                    None => Heard::Nothing,
                };
            }
            Told::Said(Tell::Ready { .. }) => return Heard::Nothing,
            Told::Said(Tell::NoSandbox) => return self.stops(Trouble::NoSandbox),
            Told::Said(Tell::Copied { copied }) => return Heard::Copied(copied),
            Told::Said(Tell::Page { page, tell }) => (page, tell),
        };
        // It may be of a tab that was closed in the meantime.
        let Some(id) = self.tab_of(page) else {
            return Heard::Nothing;
        };
        self.hear_page(id, tell)
    }

    /// Nothing more comes from the program.
    pub fn ends(&mut self) -> Heard {
        // It leaves by itself after it has told why it cannot run.
        match self.running {
            Running::No(_) => Heard::Nothing,
            Running::NotYet | Running::Yes(_) => self.stops(Trouble::Gone),
        }
    }

    fn stops(&mut self, trouble: Trouble) -> Heard {
        self.runs(Running::No(trouble));
        self.browsers.rest();
        Heard::Program
    }

    fn tab_of(&self, page: PageId) -> Option<BrowserId> {
        let mut pages = self.pages.iter();
        pages.find_map(|(id, of)| (of.id == page).then(|| id.clone()))
    }

    /// `page` belongs to `from` and is in a window of its own.
    fn opens(&mut self, from: BrowserId, page: PageId, place: Place) -> Heard {
        if let Some(id) = self.tab_of(page) {
            return Heard::ToFront(id);
        }
        let Some(opener) = self.pages.get(&from) else {
            return Heard::Nothing;
        };
        let opened = Page {
            id: page,
            view: opener.view,
            state: State::Shown,
        };
        let id = BrowserId(format!("window-{}", page.0));
        self.windows.add(id.clone(), from.clone());
        self.pages.insert(id.clone(), opened);
        Heard::Window { from, id, place }
    }

    fn hear_page(&mut self, id: BrowserId, tell: PageTell) -> Heard {
        match tell {
            PageTell::Popup { page, place } => return self.opens(id, page, place),
            PageTell::Tools { page } => return self.opens(id, page, Place::default()),
            PageTell::Closed if self.windows.has(&id) => {
                self.close(&id);
                return Heard::Tab(id);
            }
            _ => {}
        }
        let browser = self.browsers.get_mut(&id);
        let browser = browser.or_else(|| self.windows.get_mut(&id));
        let (Some(browser), Some(page)) = (browser, self.pages.get_mut(&id)) else {
            return Heard::Nothing;
        };
        match tell {
            PageTell::Picture { buffer, .. } => {
                return Heard::Drawing(id, Drawing::Picture(buffer));
            }
            PageTell::Cursor { cursor } => return Heard::Drawing(id, Drawing::Cursor(cursor)),
            PageTell::Composition { letters } => {
                return Heard::Drawing(id, Drawing::Letters(letters));
            }
            // The engine gives them as memory.
            PageTell::Buffers { .. } => return Heard::Nothing,
            PageTell::Result { id, result } => return Heard::Ran(id, result),
            PageTell::Captured { id, png } => return Heard::Captured(id, png),
            // Answers to what a page does not ask any more are lost on the way.
            PageTell::SaysNoMore => return Heard::Nothing,
            PageTell::Menu { at, menu } => {
                let lines = menu::lines(menu);
                return Heard::Wants(id, Wish::Menu { at, lines });
            }
            PageTell::Says { question, message } => {
                return Heard::Wants(id, Wish::Message { question, message });
            }
            PageTell::WantsFiles { question, wish } => {
                return Heard::Wants(id, Wish::Files { question, wish });
            }
            PageTell::Fullscreen { on } => return Heard::Wants(id, Wish::Fullscreen(on)),
            PageTell::KeyUnused {
                key,
                repeated,
                held,
                writes,
            } => {
                let key = UnusedKey {
                    key,
                    repeated,
                    held,
                    writes,
                };
                return Heard::Wants(id, Wish::Key(key));
            }
            PageTell::WantsPage { address } => {
                let address = Address::meant_by(&address);
                return match address.refused() {
                    None => Heard::WantsTab {
                        from: self.windows.tab_of(id),
                        address,
                    },
                    Some(_) => Heard::Nothing,
                };
            }
            // The page may still stay where it is. Its next address comes when it is there.
            PageTell::Leaves { .. } => return Heard::Nothing,
            PageTell::Address { address } => {
                page.state = State::Shown;
                browser.goes_to(Address::meant_by(&address));
            }
            PageTell::Icon { address } => browser.icon = address,
            PageTell::IconPicture { address, png } => {
                self.icons.add(address, png);
                self.icons.forget(&self.browsers);
            }
            PageTell::Title { title } => browser.title = title,
            PageTell::Loading {
                loading,
                back,
                forward,
            } => {
                if loading {
                    browser.error = None;
                }
                browser.is_loading = loading;
                browser.can_go_back = back;
                browser.can_go_forward = forward;
            }
            // Somebody stopped it, or it became something else, such as a file.
            PageTell::LoadFailed { reason, .. } if reason == "ERR_ABORTED" => {
                return Heard::Nothing;
            }
            PageTell::LoadFailed { address, reason } => {
                page.state = State::Failed;
                if !address.trim().is_empty() {
                    browser.goes_to(Address::meant_by(&address));
                }
                browser.is_loading = false;
                browser.error = Some(failure(reason.trim(), address.trim()));
            }
            PageTell::PageCrashed { .. } => {
                page.state = State::Failed;
                browser.is_loading = false;
                browser.error = Some(CRASHED.into());
            }
            // These two were heard above.
            PageTell::Popup { .. } | PageTell::Tools { .. } => return Heard::Nothing,
            PageTell::Closed => {
                page.state = State::Lost;
                browser.is_loading = false;
                browser.error = Some(FAILED.into());
            }
        }
        Heard::Tab(id)
    }
}

fn failure(reason: &str, address: &str) -> String {
    let reason = if reason.is_empty() { FAILED } else { reason };
    if address.is_empty() {
        reason.into()
    } else {
        format!("{reason}: {address}")
    }
}
