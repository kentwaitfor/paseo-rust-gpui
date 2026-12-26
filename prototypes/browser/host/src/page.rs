//! The one page: what the window asks of it, and what Chromium tells about it.
//!
//! All of this runs on Chromium's main thread.

use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;

use browser_link::{
    Area, Ask, Button, Cursor, Held, Key, PictureWay, PixelArea, Point, Tell, View, send,
};
use cef::*;
use serde_json::json;

use crate::keys;
use crate::pictures::{Layer, Pictures};

type Int = std::os::raw::c_int;

thread_local! {
    static PAGE: RefCell<Option<Rc<Page>>> = const { RefCell::new(None) };
}

unsafe extern "C" {
    // The crate leaves this one out.
    fn cef_version_info(entry: Int) -> Int;
}

struct Page {
    view: Cell<View>,
    pictures: RefCell<Option<Pictures>>,
    /// The list of a choice, which Chromium draws apart from the page.
    list: RefCell<Option<Layer>>,
    browser: RefCell<Option<Browser>>,
    /// Keeps the answers of scripts coming.
    answers: RefCell<Option<Registration>>,
}

pub fn forget() {
    PAGE.take();
}

/// The text that a new one takes the place of: none. CEF ignores a call without this.
const NOWHERE: Range = Range {
    from: u32::MAX,
    to: u32::MAX,
};

pub fn perform(ask: Ask) {
    if let Ask::Open {
        address,
        view,
        pictures,
    } = ask
    {
        if pictures != PictureWay::Files {
            eprintln!("This program gives its pictures only in files.");
            quit_message_loop();
            return;
        }
        if PAGE.with_borrow(Option::is_none) {
            open(&address, view);
        }
        return;
    }
    let page = PAGE.with_borrow(Clone::clone);
    let host = page.as_ref().and_then(|page| {
        page.browser
            .borrow()
            .as_ref()
            .and_then(|browser| browser.host())
    });
    let (Some(page), Some(host)) = (page.clone(), host) else {
        if let (Some(page), Ask::Resize { view }) = (page, &ask) {
            // Chromium is still opening the page. It is told once that is done.
            page.view.set(*view);
        }
        if ask == Ask::Quit {
            quit_message_loop();
        }
        return;
    };
    let browser = page.browser.borrow().clone();
    match ask {
        Ask::Open { .. } => {}
        Ask::Resize { view } => {
            let before = page.view.replace(view);
            if before.scale != view.scale {
                host.notify_screen_info_changed();
            }
            host.was_resized();
        }
        Ask::Load { address } => {
            if let Some(frame) = browser.and_then(|browser| browser.main_frame()) {
                frame.load_url(Some(&address.as_str().into()));
            }
        }
        Ask::Reload => with(browser, |browser| browser.reload()),
        Ask::Back => with(browser, |browser| browser.go_back()),
        Ask::Forward => with(browser, |browser| browser.go_forward()),
        Ask::PictureRead { buffer } => {
            let newer = page
                .pictures
                .borrow_mut()
                .as_mut()
                .is_some_and(|pictures| pictures.read(buffer));
            if newer {
                host.invalidate(PaintElementType::VIEW);
            }
        }
        Ask::Focus { focused } => host.set_focus(focused.into()),
        Ask::PointerMoved { at, held } => host.send_mouse_move_event(Some(&pointer(at, held)), 0),
        Ask::PointerLeft => {
            host.send_mouse_move_event(Some(&pointer(Point::default(), Held::default())), 1)
        }
        Ask::Button {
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
                Some(&pointer(at, held)),
                button,
                (!pressed).into(),
                clicks.into(),
            );
        }
        Ask::Wheel { at, by, held } => {
            host.send_mouse_wheel_event(
                Some(&pointer(at, held)),
                by.x.round() as Int,
                by.y.round() as Int,
            );
        }
        Ask::KeyDown {
            key,
            text,
            repeated,
            held,
        } => key_down(&host, &key, text, repeated, held),
        Ask::KeyUp { key, held } => {
            host.send_key_event(Some(&key_event(KeyEventType::KEYUP, &key, held)))
        }
        Ask::Compose { text, selected } => {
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
                Some(&NOWHERE),
                Some(&selected),
            );
        }
        Ask::Commit { text } => {
            host.ime_commit_text(Some(&text.as_str().into()), Some(&NOWHERE), 0)
        }
        Ask::CancelComposition => host.ime_cancel_composition(),
        Ask::Run { id, script } => {
            let params = json!({
                "expression": script, "awaitPromise": true, "returnByValue": true, "userGesture": true,
            });
            let message = json!({ "id": id, "method": "Runtime.evaluate", "params": params });
            if host.send_dev_tools_message(Some(message.to_string().as_bytes())) != 1 {
                tell(&Tell::Result {
                    id,
                    result: Err("The page takes no scripts now.".into()),
                });
            }
        }
        Ask::Quit => host.close_browser(1),
    }
}

fn open(address: &str, view: View) {
    let page = Rc::new(Page {
        view: Cell::new(view),
        pictures: RefCell::default(),
        list: RefCell::default(),
        browser: RefCell::default(),
        answers: RefCell::default(),
    });
    PAGE.set(Some(page.clone()));
    let window = WindowInfo {
        windowless_rendering_enabled: 1,
        ..Default::default()
    };
    let settings = BrowserSettings {
        windowless_frame_rate: 60,
        background_color: 0xFFFF_FFFF,
        ..Default::default()
    };
    let mut client = Events::new(page);
    if browser_host_create_browser(
        Some(&window),
        Some(&mut client),
        Some(&address.into()),
        Some(&settings),
        None,
        None,
    ) != 1
    {
        eprintln!("Chromium opened no page.");
        quit_message_loop();
    }
}

fn with(browser: Option<Browser>, act: impl FnOnce(&Browser)) {
    if let Some(browser) = &browser {
        act(browser);
    }
}

fn tell(what: &Tell) {
    if let Err(error) = send(&mut io::stdout().lock(), what) {
        eprintln!("The window is gone: {error}");
        quit_message_loop();
    }
}

fn pointer(at: Point, held: Held) -> MouseEvent {
    MouseEvent {
        x: at.x.floor() as Int,
        y: at.y.floor() as Int,
        modifiers: keys::flags(held),
    }
}

fn key_event(kind: KeyEventType, key: &Key, held: Held) -> KeyEvent {
    let mut event = KeyEvent {
        type_: kind,
        modifiers: keys::flags(held),
        windows_key_code: keys::code(&key.name),
        native_key_code: key
            .number
            .map_or_else(|| keys::native(&key.name), |number| number as Int),
        ..Default::default()
    };
    if let Some(unit) = key
        .plain
        .as_deref()
        .and_then(|plain| plain.encode_utf16().next())
    {
        event.character = unit;
        event.unmodified_character = unit;
    }
    event
}

fn key_down(host: &BrowserHost, key: &Key, text: Option<String>, repeated: bool, held: Held) {
    let units: Vec<u16> = match (key.name.as_str(), &text) {
        // Pages and text boxes take Enter from the letter, not from the key.
        ("enter", _) => vec![u16::from(b'\r')],
        (_, Some(text)) => text.encode_utf16().collect(),
        (_, None) => Vec::new(),
    };
    let mut event = key_event(KeyEventType::RAWKEYDOWN, key, held);
    if repeated {
        event.modifiers |= keys::REPEATED;
    }
    if let [unit] = units[..] {
        event.character = unit;
        if key.plain.is_none() {
            event.unmodified_character = unit;
        }
    }
    host.send_key_event(Some(&event));
    match (units.as_slice(), text) {
        ([_], _) => {
            event.type_ = KeyEventType::CHAR;
            event.windows_key_code = event.character.into();
            host.send_key_event(Some(&event));
        }
        ([_, _, ..], Some(text)) => {
            host.ime_commit_text(Some(&text.as_str().into()), Some(&NOWHERE), 0)
        }
        _ => {}
    }
}

impl Page {
    fn paint(&self, picture: &[u8], width: u32, height: u32, changed: PixelArea) {
        let mut pictures = self.pictures.borrow_mut();
        if !pictures
            .as_ref()
            .is_some_and(|pictures| pictures.fits(width, height))
        {
            let set = pictures.as_ref().map_or(0, |pictures| pictures.set() + 1);
            // The old ones go only now, so that the window never waits without any.
            match Pictures::new(set, width, height) {
                Ok(made) => {
                    let files = made.files().to_vec();
                    tell(&Tell::Buffers {
                        files,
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
            tell(&Tell::Picture { buffer, changed });
        }
    }

    fn pixels(&self, area: &Rect) -> PixelArea {
        let scale = self.view.get().scale;
        let pixels = |units: Int| (units.max(0) as f32 * scale).round() as u32;
        PixelArea {
            x: pixels(area.x),
            y: pixels(area.y),
            width: pixels(area.width),
            height: pixels(area.height),
        }
    }
}

fn pixel_area(area: &Rect) -> PixelArea {
    let unsigned = |value: Int| value.max(0) as u32;
    PixelArea {
        x: unsigned(area.x),
        y: unsigned(area.y),
        width: unsigned(area.width),
        height: unsigned(area.height),
    }
}

wrap_client! {
    struct Events {
        page: Rc<Page>,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(Drawing::new(self.page.clone()))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(Life::new(self.page.clone()))
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(Display::new())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(Loading::new())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(Requests::new())
        }
    }
}

wrap_render_handler! {
    struct Drawing {
        page: Rc<Page>,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                let view = self.page.view.get();
                *rect = Rect { x: 0, y: 0, width: view.width.max(1) as Int, height: view.height.max(1) as Int };
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, screen_info: Option<&mut ScreenInfo>) -> Int {
            let Some(screen) = screen_info else { return 0 };
            let view = self.page.view.get();
            let rect = Rect { x: 0, y: 0, width: view.width as Int, height: view.height as Int };
            screen.device_scale_factor = view.scale;
            screen.depth = 24;
            screen.depth_per_component = 8;
            screen.rect = rect.clone();
            screen.available_rect = rect;
            1
        }

        fn on_popup_show(&self, browser: Option<&mut Browser>, show: Int) {
            if show == 0 {
                self.page.list.take();
                if let Some(host) = browser.and_then(|browser| browser.host()) {
                    host.invalidate(PaintElementType::VIEW);
                }
            }
        }

        fn on_popup_size(&self, _browser: Option<&mut Browser>, rect: Option<&Rect>) {
            if let Some(rect) = rect {
                self.page.list.replace(Some(Layer { area: self.page.pixels(rect), picture: Vec::new() }));
            }
        }

        fn on_paint(
            &self,
            browser: Option<&mut Browser>,
            type_: PaintElementType,
            dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: Int,
            height: Int,
        ) {
            if buffer.is_null() || width <= 0 || height <= 0 {
                return;
            }
            let (width, height) = (width as u32, height as u32);
            // SAFETY: CEF gives four bytes for each pixel, and keeps them until this returns.
            let picture = unsafe { std::slice::from_raw_parts(buffer, width as usize * height as usize * 4) };
            if type_ == PaintElementType::POPUP {
                if let Some(list) = self.page.list.borrow_mut().as_mut() {
                    list.area.width = width;
                    list.area.height = height;
                    list.picture = picture.to_vec();
                }
                if let Some(host) = browser.and_then(|browser| browser.host()) {
                    host.invalidate(PaintElementType::VIEW);
                }
                return;
            }
            let changed = dirty_rects.unwrap_or_default().iter().map(pixel_area).fold(PixelArea::default(), PixelArea::union);
            self.page.paint(picture, width, height, changed);
        }

        fn on_ime_composition_range_changed(
            &self,
            _browser: Option<&mut Browser>,
            _selected_range: Option<&Range>,
            character_bounds: Option<&[Rect]>,
        ) {
            let area = |rect: &Rect| Area {
                x: rect.x as f32,
                y: rect.y as f32,
                width: rect.width as f32,
                height: rect.height as f32,
            };
            tell(&Tell::Composition { letters: character_bounds.unwrap_or_default().iter().map(area).collect() });
        }
    }
}

wrap_life_span_handler! {
    struct Life {
        page: Rc<Page>,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: Int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: Int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut Int>,
        ) -> Int {
            tell(&Tell::WantsPage { address: text(target_url) });
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            let answers = browser.host().and_then(|host| host.add_dev_tools_message_observer(Some(&mut Answers::new())));
            self.page.answers.replace(answers);
            self.page.browser.replace(Some(browser.clone()));
            // On Wayland a window knows its scale only after it was shown.
            if let Some(host) = browser.host() {
                host.notify_screen_info_changed();
                host.was_resized();
            }
            // SAFETY: it only gives a number of the loaded library. 4 to 7 are the parts of Chromium's version.
            let version: Vec<_> = (4..8).map(|entry| unsafe { cef_version_info(entry) }.to_string()).collect();
            tell(&Tell::Ready { version: version.join(".") });
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            self.page.answers.take();
            self.page.browser.take();
            quit_message_loop();
        }
    }
}

wrap_dev_tools_message_observer! {
    struct Answers {}

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            _browser: Option<&mut Browser>,
            message_id: Int,
            success: Int,
            result: Option<&[u8]>,
        ) {
            let answer: serde_json::Value = serde_json::from_slice(result.unwrap_or_default()).unwrap_or_default();
            let failure = answer.pointer("/exceptionDetails/exception/description");
            let failure = failure.or_else(|| answer.pointer("/exceptionDetails/text")).or_else(|| answer.get("message"));
            let result = match (success, failure) {
                (1, None) => Ok(answer.pointer("/result/value").cloned().unwrap_or_default()),
                (_, reason) => Err(reason.and_then(|reason| reason.as_str()).unwrap_or("The script failed.").into()),
            };
            tell(&Tell::Result { id: message_id as u32, result });
        }
    }
}

wrap_display_handler! {
    struct Display {}

    impl DisplayHandler {
        fn on_address_change(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if frame.is_some_and(|frame| frame.is_main() == 1) {
                tell(&Tell::Address { address: text(url) });
            }
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            tell(&Tell::Title { title: text(title) });
        }

        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: std::os::raw::c_ulong,
            type_: CursorType,
            _custom_cursor_info: Option<&CursorInfo>,
        ) -> Int {
            let cursor = match type_ {
                CursorType::HAND => Cursor::Hand,
                CursorType::IBEAM => Cursor::Text,
                CursorType::CROSS => Cursor::Cross,
                CursorType::GRAB => Cursor::Grab,
                CursorType::GRABBING => Cursor::Grabbing,
                CursorType::NOTALLOWED => Cursor::NotAllowed,
                CursorType::COLUMNRESIZE | CursorType::EASTWESTRESIZE => Cursor::ResizeColumn,
                CursorType::ROWRESIZE | CursorType::NORTHSOUTHRESIZE => Cursor::ResizeRow,
                CursorType::NONE => Cursor::Hidden,
                _ => Cursor::Arrow,
            };
            tell(&Tell::Cursor { cursor });
            1
        }
    }
}

wrap_load_handler! {
    struct Loading {}

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            _browser: Option<&mut Browser>,
            is_loading: Int,
            can_go_back: Int,
            can_go_forward: Int,
        ) {
            tell(&Tell::Loading { loading: is_loading == 1, back: can_go_back == 1, forward: can_go_forward == 1 });
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            if frame.is_some_and(|frame| frame.is_main() == 1) {
                tell(&Tell::LoadFailed { address: text(failed_url), reason: text(error_text) });
            }
        }
    }
}

wrap_request_handler! {
    struct Requests {}

    impl RequestHandler {
        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: Int,
            _error_string: Option<&CefString>,
        ) {
            tell(&Tell::PageCrashed { reason: format!("{status:?}, code {error_code}") });
        }
    }
}

fn text(value: Option<&CefString>) -> String {
    value.map(ToString::to_string).unwrap_or_default()
}
