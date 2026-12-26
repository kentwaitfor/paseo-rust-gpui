//! One page: what the app asks of it.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::os::raw::c_int;
use std::rc::Rc;

use cef::*;
use paseo_browser_link::{
    Ask, Button, Copied, Edit, Held, Key, Memory, PageAsk, PageId, PageTell, PixelArea, Point,
    Tell, View,
};
use serde_json::json;

use crate::events::{Events, hears};
use crate::input;
use crate::keys;
use crate::pages;
use crate::pictures::{Layer, Pictures};
use crate::post;
use crate::questions::Questions;
#[cfg(target_os = "macos")]
use crate::surfaces::{self, Drawn, Studio, Surfaces};
use crate::tell::{png, tell, tell_of};
use crate::tools::{self, ToTools};

/// What a page is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Web,
    /// The tools for developers, for the page with this number.
    Tools(PageId),
}

/// A key that went down.
pub struct Pressed {
    pub key: Key,
    pub repeated: bool,
    pub held: Held,
}

/// Nothing of the system is made for a page.
pub fn window_of_pages() -> WindowInfo {
    WindowInfo {
        windowless_rendering_enabled: 1,
        #[cfg(target_os = "macos")]
        shared_texture_enabled: Studio::is_open().into(),
        ..Default::default()
    }
}

pub struct Page {
    pub id: PageId,
    pub view: Cell<View>,
    pictures: RefCell<Option<Pictures>>,
    /// The list of a choice, which Chromium draws apart from the page.
    pub list: RefCell<Option<Layer>>,
    pub questions: Questions,
    /// Keys that went down and that Chromium may still give back.
    keys: RefCell<VecDeque<Pressed>>,
    /// Whether what is typed goes into a text.
    #[cfg(target_os = "macos")]
    pub writes: Cell<bool>,
    pub kind: Kind,
    /// The page with the tools for this one.
    tools: RefCell<Option<(Rc<Page>, Option<Registration>)>>,
    #[cfg(target_os = "macos")]
    surfaces: RefCell<Option<Surfaces>>,
    /// The same list, where pictures are surfaces.
    #[cfg(target_os = "macos")]
    pub list_surface: RefCell<Option<surfaces::Layer>>,
    state: RefCell<State>,
}

enum State {
    /// Chromium still opens it. What is asked until then waits.
    Opening(Vec<PageAsk>),
    Open {
        browser: Browser,
        /// Keeps the answers of scripts coming.
        answers: Option<Registration>,
    },
    Closed,
}

pub fn settings_of_pages() -> BrowserSettings {
    BrowserSettings {
        windowless_frame_rate: 60,
        // A page without a background lets the app shine through, as in Paseo.
        background_color: 0,
        ..Default::default()
    }
}

impl Page {
    pub fn new(id: PageId, view: View, kind: Kind) -> Self {
        Self {
            id,
            view: Cell::new(view),
            pictures: RefCell::default(),
            list: RefCell::default(),
            questions: Questions::default(),
            keys: RefCell::default(),
            #[cfg(target_os = "macos")]
            writes: Cell::default(),
            kind,
            tools: RefCell::default(),
            #[cfg(target_os = "macos")]
            surfaces: RefCell::default(),
            #[cfg(target_os = "macos")]
            list_surface: RefCell::default(),
            state: RefCell::new(State::Opening(Vec::new())),
        }
    }

    pub fn open(self: &Rc<Self>, address: &str) -> bool {
        let mut client = Events::new(self.clone());
        browser_host_create_browser(
            Some(&window_of_pages()),
            Some(&mut client),
            Some(&address.into()),
            Some(&settings_of_pages()),
            None,
            None,
        ) == 1
    }

    fn open_tools(&self, host: &BrowserHost) {
        let known = self.tools.borrow().as_ref().map(|(tools, _)| tools.clone());
        let tools = known.unwrap_or_else(|| {
            let tools = pages::tools(self);
            let hears = host.add_dev_tools_message_observer(Some(&mut ToTools::new(tools.clone())));
            self.tools.replace(Some((tools.clone(), hears)));
            if !tools.open("about:blank") {
                pages::closed(tools.id);
            }
            tools
        });
        self.tell(PageTell::Tools { page: tools.id });
    }

    fn browser(&self) -> Option<Browser> {
        match &*self.state.borrow() {
            State::Open { browser, .. } => Some(browser.clone()),
            State::Opening(_) | State::Closed => None,
        }
    }

    /// The page with this number is closed. If it was the one with the tools, nothing they changed stays.
    pub fn loses(&self, closed: PageId) {
        let is_it = |(tools, _): &mut (Rc<Self>, _)| tools.id == closed;
        if self.tools.borrow_mut().take_if(is_it).is_none() {
            return;
        }
        if let State::Open { browser, answers } = &mut *self.state.borrow_mut() {
            // Chromium forgets what a listener wanted once there is none.
            answers.take();
            *answers = browser.host().and_then(|host| hears(&host, self));
        }
    }

    /// As the page with tools, passes on what the other page says.
    pub fn hear_as_tools(&self, message: &str) {
        if let Some(frame) = self.browser().and_then(|browser| browser.main_frame()) {
            frame.execute_java_script(Some(&tools::script(message).as_str().into()), None, 0);
        }
    }

    /// Passes on what the tools for this page say.
    pub fn hear_from_tools(&self, message: &str) {
        if let Some(host) = self.browser().and_then(|browser| browser.host()) {
            host.send_dev_tools_message(Some(message.as_bytes()));
        }
    }

    /// Chromium has opened it.
    pub fn opened(&self, browser: &Browser, answers: Option<Registration>) {
        let open = State::Open {
            browser: browser.clone(),
            answers,
        };
        let State::Opening(waiting) = self.state.replace(open) else {
            return;
        };
        for ask in waiting {
            if ask == PageAsk::Close {
                // Chromium crashes when a page closes while it is told of its opening.
                post(Ask::Page { page: self.id, ask });
            } else {
                self.perform(ask);
            }
        }
    }

    pub fn closed(&self) {
        if let Some((tools, _)) = self.tools.take() {
            // Chromium is still busy with this page.
            post(Ask::Page {
                page: tools.id,
                ask: PageAsk::Close,
            });
        }
        self.questions.close();
        self.state.replace(State::Closed);
    }

    /// The key with this number that went down, and what was held then. Those before it were used.
    pub fn pressed(&self, number: c_int) -> Option<Pressed> {
        let mut keys = self.keys.borrow_mut();
        let at = keys
            .iter()
            .position(|pressed| keys::code(&pressed.key.name) == number)?;
        keys.drain(..=at).next_back()
    }

    pub fn tell(&self, what: PageTell) {
        tell_of(self.id, what);
    }

    pub fn perform(&self, ask: PageAsk) {
        let browser = match &mut *self.state.borrow_mut() {
            State::Opening(waiting) => {
                if let PageAsk::Resize { view } = ask {
                    // Chromium asks for this while it opens the page.
                    self.view.set(view);
                }
                waiting.push(ask);
                return;
            }
            State::Open { browser, .. } => browser.clone(),
            State::Closed => return,
        };
        if let Some(host) = browser.host() {
            self.ask(&browser, &host, ask);
        }
    }

    fn ask(&self, browser: &Browser, host: &BrowserHost, ask: PageAsk) {
        match ask {
            PageAsk::Resize { view } => {
                let before = self.view.replace(view);
                if before.scale != view.scale {
                    host.notify_screen_info_changed();
                }
                host.was_resized();
            }
            PageAsk::Load { address } => {
                if let Some(frame) = browser.main_frame() {
                    frame.load_url(Some(&address.as_str().into()));
                }
            }
            PageAsk::Reload { anew: false } => browser.reload(),
            PageAsk::Reload { anew: true } => browser.reload_ignore_cache(),
            PageAsk::Stop => browser.stop_load(),
            PageAsk::Back => browser.go_back(),
            PageAsk::Forward => browser.go_forward(),
            PageAsk::PictureRead { buffer } => {
                let newer = self
                    .pictures
                    .borrow_mut()
                    .as_mut()
                    .is_some_and(|pictures| pictures.read(buffer));
                #[cfg(target_os = "macos")]
                let newer = newer
                    || self
                        .surfaces
                        .borrow_mut()
                        .as_mut()
                        .is_some_and(|surfaces| surfaces.read(buffer));
                if newer {
                    host.invalidate(PaintElementType::VIEW);
                }
            }
            PageAsk::Focus { focused } => host.set_focus(focused.into()),
            PageAsk::PointerMoved { at, held } => {
                host.send_mouse_move_event(Some(&input::pointer(at, held)), 0)
            }
            PageAsk::PointerLeft => host
                .send_mouse_move_event(Some(&input::pointer(Point::default(), Held::default())), 1),
            PageAsk::Button {
                at,
                button,
                pressed,
                clicks,
                held,
            } => {
                let button = match button {
                    Button::Left => MouseButtonType::LEFT,
                    Button::Middle => MouseButtonType::MIDDLE,
                    Button::Right => MouseButtonType::RIGHT,
                };
                host.send_mouse_click_event(
                    Some(&input::pointer(at, held)),
                    button,
                    (!pressed).into(),
                    clicks.into(),
                );
            }
            PageAsk::Wheel { at, by, held } => {
                host.send_mouse_wheel_event(
                    Some(&input::pointer(at, held)),
                    by.x.round() as c_int,
                    by.y.round() as c_int,
                );
            }
            PageAsk::KeyDown {
                key,
                text,
                repeated,
                held,
            } => {
                #[cfg(target_os = "macos")]
                if self.writes.get() && input::edit(host, &key, repeated, held) {
                    return;
                }
                {
                    let mut keys = self.keys.borrow_mut();
                    keys.push_back(Pressed {
                        key: key.clone(),
                        repeated,
                        held,
                    });
                    // Nobody types that fast.
                    if keys.len() > 32 {
                        keys.pop_front();
                    }
                }
                input::key_down(host, &key, text, repeated, held);
            }
            PageAsk::KeyUp { key, held } => {
                host.send_key_event(Some(&input::key_event(KeyEventType::KEYUP, &key, held)))
            }
            PageAsk::Compose { text, selected } => {
                let line = CompositionUnderline {
                    range: Range {
                        from: 0,
                        to: text.encode_utf16().count() as u32,
                    },
                    color: 0xFF00_0000,
                    ..Default::default()
                };
                let selected = Range {
                    from: selected.0,
                    to: selected.1,
                };
                host.ime_set_composition(
                    Some(&text.as_str().into()),
                    Some(&[line]),
                    Some(&input::NOWHERE),
                    Some(&selected),
                );
            }
            PageAsk::Commit { text } => {
                host.ime_commit_text(Some(&text.as_str().into()), Some(&input::NOWHERE), 0)
            }
            PageAsk::CancelComposition => host.ime_cancel_composition(),
            PageAsk::Run { id, script } => {
                let params = json!({
                    "expression": script, "awaitPromise": true, "returnByValue": true, "userGesture": true,
                });
                let message = json!({ "id": tools::SCRIPTS + id.0 as c_int, "method": "Runtime.evaluate", "params": params });
                if host.send_dev_tools_message(Some(message.to_string().as_bytes())) != 1 {
                    self.tell(PageTell::Result {
                        id,
                        result: Err("The page takes no scripts now.".into()),
                    });
                }
            }
            PageAsk::Capture { id, area } => {
                let clip = json!({ "x": area.x, "y": area.y, "width": area.width, "height": area.height, "scale": 1 });
                let message = json!({ "id": tools::CAPTURES + id.0 as c_int, "method": "Page.captureScreenshot", "params": { "clip": clip } });
                if host.send_dev_tools_message(Some(message.to_string().as_bytes())) != 1 {
                    self.tell(PageTell::Captured { id, png: None });
                }
            }
            PageAsk::Edit { edit } => {
                if let Some(frame) = browser.focused_frame() {
                    match edit {
                        Edit::Undo => frame.undo(),
                        Edit::Redo => frame.redo(),
                        Edit::Cut => frame.cut(),
                        Edit::Copy => frame.copy(),
                        Edit::Paste => frame.paste(),
                        Edit::SelectAll => frame.select_all(),
                    }
                }
            }
            PageAsk::CopyImage { address } => {
                host.download_image(
                    Some(&address.as_str().into()),
                    0,
                    0,
                    0,
                    Some(&mut ImageReady::new()),
                );
            }
            PageAsk::Download { address } => host.start_download(Some(&address.as_str().into())),
            PageAsk::ReplaceWord { word } => host.replace_misspelling(Some(&word.as_str().into())),
            PageAsk::LearnWord { word } => host.add_word_to_dictionary(Some(&word.as_str().into())),
            PageAsk::Answer { question, yes } => self.questions.answer(question, yes),
            PageAsk::Files { question, files } => self.questions.give(question, &files),
            PageAsk::LeaveFullscreen => host.exit_fullscreen(0),
            PageAsk::OpenTools => self.open_tools(host),
            PageAsk::Close => host.close_browser(1),
        }
    }

    pub fn paint(&self, picture: &[u8], width: u32, height: u32, changed: PixelArea) {
        let mut pictures = self.pictures.borrow_mut();
        if !pictures
            .as_ref()
            .is_some_and(|pictures| pictures.fits(width, height))
        {
            let set = pictures.as_ref().map_or(0, |pictures| pictures.set() + 1);
            // The old ones go only now, so that the app never waits without any.
            match Pictures::new(self.id, set, width, height) {
                Ok(made) => {
                    let memory = Memory::Files {
                        files: made.files().to_vec(),
                    };
                    self.tell(PageTell::Buffers {
                        memory,
                        width_pixels: width,
                        height_pixels: height,
                    });
                    *pictures = Some(made);
                }
                Err(error) => {
                    eprintln!("No memory for the pictures: {error}");
                    return;
                }
            }
        }
        let list = self.list.borrow();
        if let Some(pictures) = pictures.as_mut()
            && let Some((buffer, changed)) = pictures.draw(picture, changed, list.as_slice())
        {
            self.tell(PageTell::Picture { buffer, changed });
        }
    }

    /// The same for a picture that the graphics chip keeps. Tells whether it has to be drawn again a little later.
    #[cfg(target_os = "macos")]
    pub fn paint_surface(
        &self,
        picture: &paseo_browser_surfaces::Surface,
        changed: PixelArea,
    ) -> std::io::Result<bool> {
        let (width, height) = (picture.width(), picture.height());
        let mut surfaces = self.surfaces.borrow_mut();
        let surfaces = match &mut *surfaces {
            Some(surfaces) if surfaces.fits(width, height) => surfaces,
            other => {
                let set = other.as_ref().map_or(0, |surfaces| surfaces.set() + 1);
                let made = Surfaces::new(self.id, set, width, height)?;
                self.tell(PageTell::Buffers {
                    memory: Memory::Surfaces {
                        count: surfaces::COUNT,
                    },
                    width_pixels: width,
                    height_pixels: height,
                });
                other.insert(made)
            }
        };
        let (list, list_surface) = (self.list.borrow(), self.list_surface.borrow());
        let over = list_surface
            .as_ref()
            .zip(list.as_ref().map(|list| list.area));
        Ok(match surfaces.draw(picture, changed, over)? {
            Drawn::Sent(buffer, changed) => {
                self.tell(PageTell::Picture { buffer, changed });
                false
            }
            Drawn::AppIsBusy => false,
            Drawn::ScreenIsBusy => true,
        })
    }

    pub fn pixels(&self, area: &Rect) -> PixelArea {
        let scale = self.view.get().scale;
        let pixels = |units: c_int| (units.max(0) as f32 * scale).round() as u32;
        PixelArea {
            x: pixels(area.x),
            y: pixels(area.y),
            width: pixels(area.width),
            height: pixels(area.height),
        }
    }
}

// Copies a picture as soon as it is there.
wrap_download_image_callback! {
    struct ImageReady {}

    impl DownloadImageCallback {
        fn on_download_image_finished(&self, _address: Option<&CefString>, _status: c_int, image: Option<&mut Image>) {
            let Some(png) = image.and_then(|image| png(image)) else { return };
            let copied = Copied { text: None, png: Some(png) };
            #[cfg(target_os = "linux")]
            crate::clipboard::put(copied.clone());
            tell(&Tell::Copied { copied });
        }
    }
}
