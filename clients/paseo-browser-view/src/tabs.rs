//! All browser tabs of the app, whether they are on the screen or not.

use std::collections::BTreeMap;
use std::io;

use async_channel::Receiver;
use gpui::{App, Context, EntityId, EventEmitter, Task, WeakEntity, Window};
use paseo_browser::Viewport;
use paseo_browser::{
    Address, Browser, BrowserId, Browsers, Drawing, Engine, Heard, Icons, Pages, Running, Told,
    Trouble, Wish,
};
use paseo_browser_link::{Ask, Copied, PageAsk, Place, View};
use paseo_ui::storage::storage;

use crate::clipboard;
use crate::pane::BrowserPane;
use crate::picture::{Shown, Surface};

/// The program, and what it tells. That ends when the program does.
pub type Started = (Box<dyn Engine>, Receiver<Told>);

/// Starts the program with the pages.
pub type Start = Box<dyn Fn() -> io::Result<Started>>;

pub enum BrowserEvent {
    /// Its address, its title or whether it loads.
    Changed(BrowserId),
    /// Only what the page looks like.
    Drawn(BrowserId),
    /// The program started or stopped, and with it all pages.
    Program,
    /// The page of `from` asked for a tab beside it.
    WantsTab { from: BrowserId, address: Address },
    /// Only this pane does what the page asks. There can be more of them, in other windows.
    Wants { pane: EntityId, wish: Wish },
    /// This pane opens the window that belongs to its page, or brings it to the front.
    Window {
        pane: EntityId,
        id: BrowserId,
        place: Place,
    },
    /// The window of this page has to be seen.
    ToFront(BrowserId),
}

pub struct BrowserTabs {
    pages: Pages,
    start: Option<Start>,
    surfaces: BTreeMap<BrowserId, Surface>,
    /// Those that show a page. The one that somebody used last is at the end.
    panes: Vec<(BrowserId, WeakEntity<BrowserPane>)>,
    /// What the pages have of the clipboard of the system.
    shared: Option<Copied>,
    /// As it was written last.
    kept: Option<String>,
    kept_icons: Option<String>,
    _hearing: Task<()>,
}

impl EventEmitter<BrowserEvent> for BrowserTabs {}

impl BrowserTabs {
    /// With the tabs from the last time. The program starts with the first page that is shown.
    pub fn new(start: Option<Start>, cx: &mut Context<Self>) -> Self {
        let kept = storage(cx).read(Browsers::NAME);
        let icons = storage(cx).read(Icons::NAME);
        Self {
            pages: Pages::new(
                Browsers::read(kept.as_deref()),
                Icons::read(icons.as_deref()),
            ),
            start,
            surfaces: BTreeMap::new(),
            panes: Vec::new(),
            shared: None,
            kept,
            kept_icons: icons,
            _hearing: Task::ready(()),
        }
    }

    /// Whether this app can show web pages at all.
    pub fn is_possible(&self) -> bool {
        self.start.is_some()
    }

    pub fn get(&self, id: &BrowserId) -> Option<&Browser> {
        self.pages.get(id)
    }

    /// Whether it is a window that a page opened, and not a tab.
    pub(crate) fn is_window(&self, id: &BrowserId) -> bool {
        self.pages.is_window(id)
    }

    /// The picture of its page, as a PNG in base64.
    pub fn icon(&self, id: &BrowserId) -> Option<&str> {
        self.pages.icon(id)
    }

    pub(crate) fn trouble(&self) -> Option<Trouble> {
        self.pages.trouble()
    }

    /// `at` is in milliseconds since 1970. The page is opened when somebody sees it.
    pub fn open(&mut self, id: BrowserId, address: Option<&str>, at: i64, cx: &mut Context<Self>) {
        self.pages.add(Browser::new(id.clone(), address, at));
        self.changed(id, cx);
    }

    pub fn close(&mut self, id: &BrowserId, cx: &mut Context<Self>) {
        self.pages.remove(id);
        self.changed(id.clone(), cx);
    }

    pub fn go(&mut self, id: &BrowserId, typed: &str, cx: &mut Context<Self>) {
        self.pages.go(id, typed);
        self.changed(id.clone(), cx);
    }

    pub fn refresh(&mut self, id: &BrowserId, cx: &mut Context<Self>) {
        self.pages.refresh(id);
        self.changed(id.clone(), cx);
    }

    pub fn reload_all(&mut self, id: &BrowserId, cx: &mut Context<Self>) {
        self.pages.reload_all(id);
        self.changed(id.clone(), cx);
    }

    pub fn resize(&mut self, id: &BrowserId, viewport: Viewport, cx: &mut Context<Self>) {
        self.pages.resize(id, viewport);
        self.changed(id.clone(), cx);
    }

    /// Starts the program once more after it was missing or has stopped. The tabs on the screen open their pages again.
    pub(crate) fn start_again(&mut self, cx: &mut Context<Self>) {
        self.pages.runs(Running::NotYet);
        cx.emit(BrowserEvent::Program);
        cx.notify();
    }

    pub(crate) fn ask(&mut self, id: &BrowserId, ask: PageAsk) {
        self.pages.ask(id, ask);
    }

    /// Somebody uses this pane now, so what its page asks is for it.
    pub(crate) fn uses(&mut self, id: &BrowserId, pane: WeakEntity<BrowserPane>) {
        self.panes
            .retain(|(_, other)| *other != pane && other.upgrade().is_some());
        self.panes.push((id.clone(), pane));
    }

    fn pane(&self, id: &BrowserId) -> Option<EntityId> {
        let mut panes = self.panes.iter().rev();
        let own = |(of, pane): &(BrowserId, WeakEntity<BrowserPane>)| {
            let pane = pane.upgrade().filter(|_| of == id);
            pane.map(|pane| pane.entity_id())
        };
        panes.find_map(own)
    }

    /// Call this before a page pastes.
    pub(crate) fn share_clipboard(&mut self, cx: &App) {
        if cfg!(target_os = "macos") {
            return;
        }
        let Some(copied) = clipboard::read(cx) else {
            return;
        };
        if self.shared.as_ref() != Some(&copied) {
            let copied = self.shared.insert(copied).clone();
            self.pages.ask_program(&Ask::Clipboard { copied });
        }
    }

    pub(crate) fn is_shown(&self, id: &BrowserId) -> bool {
        self.pages.is_shown(id)
    }

    /// The tab is on the screen, with this much room for its page.
    pub(crate) fn show(&mut self, id: &BrowserId, view: View, cx: &mut Context<Self>) {
        if self.pages.has_to_start() && self.get(id).is_some() {
            self.start(cx);
        }
        if self.pages.show(id, view) {
            self.changed(id.clone(), cx);
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(start) = &self.start else { return };
        match start() {
            Ok((engine, told)) => {
                self.shared = None;
                self.pages.runs(Running::Yes(engine));
                self._hearing = cx.spawn(async move |tabs, cx| {
                    while let Ok(told) = told.recv().await {
                        if tabs.update(cx, |tabs, cx| tabs.hear(told, cx)).is_err() {
                            return;
                        }
                    }
                    let ends = |tabs: &mut Self, cx: &mut Context<Self>| {
                        let heard = tabs.pages.ends();
                        tabs.heard(heard, cx);
                    };
                    // The app may be gone.
                    let _ = tabs.update(cx, ends);
                });
            }
            Err(error) => {
                eprintln!("The browser does not start: {error}");
                self.pages.runs(Running::No(Trouble::Missing));
                cx.emit(BrowserEvent::Program);
                cx.notify();
            }
        }
    }

    fn hear(&mut self, told: Told, cx: &mut Context<Self>) {
        let heard = self.pages.hear(told);
        self.heard(heard, cx);
    }

    fn heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        match heard {
            Heard::Nothing => {}
            Heard::Tab(id) => self.changed(id, cx),
            Heard::Program => {
                self.forget(|_, _| false, cx);
                cx.emit(BrowserEvent::Program);
                cx.notify();
            }
            Heard::Drawing(id, drawing) => {
                let surface = self.surfaces.entry(id.clone()).or_default();
                match drawing {
                    Drawing::Pictures(memory) => surface.gets_memory(memory),
                    Drawing::Picture(buffer) => surface.gets(buffer),
                    Drawing::Cursor(cursor) => surface.cursor = cursor,
                    Drawing::Letters(letters) => surface.letters = letters,
                }
                cx.emit(BrowserEvent::Drawn(id));
            }
            Heard::WantsTab { from, address } => cx.emit(BrowserEvent::WantsTab { from, address }),
            Heard::Window { from, id, place } => match self.pane(&from) {
                Some(pane) => cx.emit(BrowserEvent::Window { pane, id, place }),
                None => self.close(&id, cx),
            },
            Heard::ToFront(id) => cx.emit(BrowserEvent::ToFront(id)),
            Heard::Wants(id, wish) => match (self.pane(&id), wish) {
                (Some(pane), wish) => cx.emit(BrowserEvent::Wants { pane, wish }),
                // The page waits for these.
                (None, Wish::Message { question, .. }) => {
                    let yes = false;
                    self.ask(&id, PageAsk::Answer { question, yes });
                }
                (None, Wish::Files { question, .. }) => {
                    let files = Vec::new();
                    self.ask(&id, PageAsk::Files { question, files });
                }
                (None, Wish::Menu { .. } | Wish::Fullscreen(_) | Wish::Key(_)) => {}
            },
            Heard::Copied(copied) => {
                clipboard::write(&copied, cx);
                self.shared = Some(copied);
            }
        }
    }

    /// Lets go of the pictures of all pages but those that stay.
    fn forget(&mut self, stays: impl Fn(&Pages, &BrowserId) -> bool, cx: &mut Context<Self>) {
        let gone = |id: &BrowserId, _: &mut Surface| !stays(&self.pages, id);
        for (_, surface) in self.surfaces.extract_if(.., gone) {
            if let Some(picture) = surface.shown.and_then(Shown::image) {
                cx.drop_image(picture, None);
            }
        }
    }

    fn changed(&mut self, id: BrowserId, cx: &mut Context<Self>) {
        self.forget(|pages, id| pages.get(id).is_some(), cx);
        let text = self.pages.browsers().text();
        if self.kept.as_ref() != Some(&text) {
            storage(cx).write(Browsers::NAME, &text);
            self.kept = Some(text);
        }
        let icons = self.pages.icons().text();
        if self.kept_icons.as_ref() != Some(&icons) {
            storage(cx).write(Icons::NAME, &icons);
            self.kept_icons = Some(icons);
        }
        cx.emit(BrowserEvent::Changed(id));
        cx.notify();
    }

    pub(crate) fn surface(&self, id: &BrowserId) -> Option<&Surface> {
        self.surfaces.get(id)
    }

    /// The newest picture of the page. Call this only to draw it.
    pub(crate) fn picture(
        &mut self,
        id: &BrowserId,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Shown> {
        let surface = self.surfaces.get_mut(id)?;
        let (before, free) = surface.read();
        let shown = surface.shown.clone();
        for buffer in free {
            self.pages.ask(id, PageAsk::PictureRead { buffer });
        }
        if let Some(before) = before {
            cx.drop_image(before, Some(window));
        }
        shown.filter(|_| self.is_shown(id))
    }
}
