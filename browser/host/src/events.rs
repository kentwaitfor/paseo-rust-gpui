//! What Chromium tells about a page.

use std::os::raw::c_int;
use std::rc::Rc;

use cef::*;
use paseo_browser_link::{Area, CaptureId, Cursor, PageId, PageTell, PixelArea, Place, ScriptId};

use crate::menus::Menus;
use crate::page::{Kind, Page, Pressed, settings_of_pages, window_of_pages};
use crate::pages;
use crate::pictures::Layer;
use crate::questions::{Dialogs, Downloads, FileDialogs};
use crate::tell::{png, tell_of, text};
use crate::tools;

/// How the system names a cursor. The `cef` crate has no name for it on macOS.
#[cfg(not(target_os = "macos"))]
type SystemCursor = CursorHandle;
#[cfg(target_os = "macos")]
type SystemCursor = *mut u8;

/// What the system said of a key. Nothing here did, so this is never there.
#[cfg(target_os = "linux")]
type SystemEvent<'a> = Option<&'a mut sys::XEvent>;
#[cfg(target_os = "macos")]
type SystemEvent<'a> = *mut u8;

fn pixel_area(area: &Rect) -> PixelArea {
    let unsigned = |value: c_int| value.max(0) as u32;
    PixelArea {
        x: unsigned(area.x),
        y: unsigned(area.y),
        width: unsigned(area.width),
        height: unsigned(area.height),
    }
}

/// Whether a page may go there. Files of this machine and other programs are not for it.
fn is_from_the_web(address: &str) -> bool {
    address.starts_with("https:") || address.starts_with("http:") || address == "about:blank"
}

fn place(features: &PopupFeatures) -> Place {
    let given = |is_set: c_int, value: c_int| (is_set == 1).then_some(value);
    let size = |is_set, value| given(is_set, value).and_then(|value| u32::try_from(value).ok());
    Place {
        x: given(features.x_set, features.x),
        y: given(features.y_set, features.y),
        width: size(features.width_set, features.width),
        height: size(features.height_set, features.height),
    }
}

fn changed_area(parts: Option<&[Rect]>) -> PixelArea {
    let parts = parts.unwrap_or_default().iter().map(pixel_area);
    parts.fold(PixelArea::default(), PixelArea::union)
}

#[cfg(target_os = "macos")]
wrap_task! {
    struct Again {
        host: BrowserHost,
    }

    impl Task {
        fn execute(&self) {
            self.host.invalidate(PaintElementType::VIEW);
        }
    }
}

wrap_client! {
    pub struct Events {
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
            Some(Display::new(self.page.clone()))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(Loading::new(self.page.clone()))
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(Requests::new(self.page.clone()))
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(Dialogs::new(self.page.clone()))
        }

        fn dialog_handler(&self) -> Option<DialogHandler> {
            Some(FileDialogs::new(self.page.clone()))
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(Menus::new(self.page.clone()))
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(Downloads::new(self.page.clone()))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(NoPermissions::new())
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(Keyboard::new(self.page.clone()))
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
                *rect = Rect { x: 0, y: 0, width: view.width.max(1) as c_int, height: view.height.max(1) as c_int };
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, screen_info: Option<&mut ScreenInfo>) -> c_int {
            let Some(screen) = screen_info else { return 0 };
            let view = self.page.view.get();
            let rect = Rect { x: 0, y: 0, width: view.width as c_int, height: view.height as c_int };
            screen.device_scale_factor = view.scale;
            screen.depth = 24;
            screen.depth_per_component = 8;
            screen.rect = rect.clone();
            screen.available_rect = rect;
            1
        }

        #[cfg(target_os = "macos")]
        fn on_virtual_keyboard_requested(&self, _browser: Option<&mut Browser>, input_mode: TextInputMode) {
            self.page.writes.set(input_mode != TextInputMode::NONE);
        }

        fn on_popup_show(&self, browser: Option<&mut Browser>, show: c_int) {
            if show == 0 {
                self.page.list.take();
                #[cfg(target_os = "macos")]
                self.page.list_surface.take();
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
            width: c_int,
            height: c_int,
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
            self.page.paint(picture, width, height, changed_area(dirty_rects));
        }

        #[cfg(target_os = "macos")]
        fn on_accelerated_paint(
            &self,
            browser: Option<&mut Browser>,
            type_: PaintElementType,
            dirty_rects: Option<&[Rect]>,
            info: Option<&AcceleratedPaintInfo>,
        ) {
            let lent = info.and_then(|info| std::ptr::NonNull::new(info.shared_texture_io_surface));
            let (Some(lent), Some(host)) = (lent, browser.and_then(|browser| browser.host())) else { return };
            // SAFETY: CEF lends a surface until this returns.
            let picture = unsafe { paseo_browser_surfaces::Surface::of_system(lent) };
            let drawn = if type_ == PaintElementType::POPUP {
                crate::surfaces::Layer::copied(&picture).map(|copy| {
                    self.page.list_surface.replace(Some(copy));
                    if let Some(list) = self.page.list.borrow_mut().as_mut() {
                        (list.area.width, list.area.height) = (picture.width(), picture.height());
                    }
                    host.invalidate(PaintElementType::VIEW);
                })
            } else {
                self.page.paint_surface(&picture, changed_area(dirty_rects)).map(|again| {
                    if again {
                        post_delayed_task(ThreadId::UI, Some(&mut Again::new(host)), 8);
                    }
                })
            };
            if let Err(error) = drawn {
                eprintln!("A picture is lost: {error}");
            }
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
            self.page.tell(PageTell::Composition { letters: character_bounds.unwrap_or_default().iter().map(area).collect() });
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
            popup_id: c_int,
            target_url: Option<&CefString>,
            target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            _user_gesture: c_int,
            popup_features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut c_int>,
        ) -> c_int {
            let address = text(target_url);
            if !address.is_empty() && !is_from_the_web(&address) {
                return 1;
            }
            let name = text(target_frame_name);
            let is_named = !name.is_empty() && name != "_blank";
            let asks_for_window = popup_features.is_some_and(|features| features.is_popup == 1);
            let gets_window = matches!(target_disposition, WindowOpenDisposition::NEW_POPUP | WindowOpenDisposition::NEW_WINDOW)
                && (asks_for_window || is_named);
            let (true, Some(features), Some(window), Some(client), Some(settings)) =
                (gets_window, popup_features, window_info, client, settings)
            else {
                self.page.tell(PageTell::WantsPage { address });
                return 1;
            };
            // It has to stay a window of this page: sites sign people in and take payments that way.
            let place = place(features);
            let page = pages::popup(&self.page, popup_id, place);
            *window = window_of_pages();
            *settings = settings_of_pages();
            *client = Some(Events::new(page.clone()));
            self.page.tell(PageTell::Popup { page: page.id, place });
            0
        }

        fn on_before_popup_aborted(&self, _browser: Option<&mut Browser>, popup_id: c_int) {
            pages::popup_failed(self.page.id, popup_id);
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let (page, Some(browser)) = (&self.page, browser) else { return };
            let Some(host) = browser.host() else { return };
            page.opened(browser, hears(&host, page));
            // The view may have changed before Chromium listened to that.
            host.notify_screen_info_changed();
            host.was_resized();
            if matches!(page.kind, Kind::Tools(_)) {
                tools::prepare(&host);
            }
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            self.page.closed();
            pages::closed(self.page.id);
        }
    }
}

/// Hears what comes back from scripts in the page.
pub fn hears(host: &BrowserHost, page: &Page) -> Option<Registration> {
    host.add_dev_tools_message_observer(Some(&mut Answers::new(page.id, page.kind)))
}

wrap_dev_tools_message_observer! {
    struct Answers {
        page: PageId,
        kind: Kind,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            browser: Option<&mut Browser>,
            message_id: c_int,
            success: c_int,
            result: Option<&[u8]>,
        ) {
            let answer = || -> serde_json::Value {
                serde_json::from_slice(result.unwrap_or_default()).unwrap_or_default()
            };
            if (tools::CAPTURES..tools::SCRIPTS).contains(&message_id) {
                let id = CaptureId((message_id - tools::CAPTURES) as u32);
                let png = answer()["data"].as_str().filter(|_| success == 1).map(str::to_owned);
                tell_of(self.page, PageTell::Captured { id, png });
                return;
            }
            let id = message_id - tools::SCRIPTS;
            if id < 0 {
                // It is of the tools.
                if let (Kind::Tools(_), Some(browser)) = (self.kind, browser) {
                    tools::load(browser, message_id);
                }
                return;
            }
            let answer = answer();
            let failure = answer.pointer("/exceptionDetails/exception/description");
            let failure = failure.or_else(|| answer.pointer("/exceptionDetails/text")).or_else(|| answer.get("message"));
            let result = match (success, failure) {
                (1, None) => Ok(answer.pointer("/result/value").cloned().unwrap_or_default()),
                (_, reason) => Err(reason.and_then(|reason| reason.as_str()).unwrap_or("The script failed.").into()),
            };
            tell_of(self.page, PageTell::Result { id: ScriptId(id as u32), result });
        }

        fn on_dev_tools_event(&self, _browser: Option<&mut Browser>, method: Option<&CefString>, params: Option<&[u8]>) {
            if let Kind::Tools(of) = self.kind
                && let Some(message) = tools::to_page(&text(method), params.unwrap_or_default())
            {
                pages::hear_from_tools(of, &message);
            }
        }
    }
}

wrap_display_handler! {
    struct Display {
        page: Rc<Page>,
    }

    impl DisplayHandler {
        fn on_address_change(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if frame.is_some_and(|frame| frame.is_main() == 1) {
                self.page.tell(PageTell::Address { address: text(url) });
            }
        }

        fn on_favicon_urlchange(&self, browser: Option<&mut Browser>, icon_urls: Option<&mut CefStringList>) {
            let address = icon_urls.and_then(|icons| std::mem::take(icons).into_iter().next());
            self.page.tell(PageTell::Icon { address: address.clone() });
            let host = browser.and_then(|browser| browser.host());
            let address = address.filter(|address| is_from_the_web(address) || address.starts_with("data:"));
            if let Some((host, address)) = host.zip(address) {
                let mut ready = IconReady::new(self.page.clone(), address.clone());
                host.download_image(Some(&address.as_str().into()), 1, ICON_SIZE, 0, Some(&mut ready));
            }
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            self.page.tell(PageTell::Title { title: text(title) });
        }

        fn on_fullscreen_mode_change(&self, _browser: Option<&mut Browser>, fullscreen: c_int) {
            self.page.tell(PageTell::Fullscreen { on: fullscreen == 1 });
        }

        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: SystemCursor,
            type_: CursorType,
            _custom_cursor_info: Option<&CursorInfo>,
        ) -> c_int {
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
            self.page.tell(PageTell::Cursor { cursor });
            1
        }
    }
}

/// The largest picture of a page that the app gets. It draws them much smaller.
const ICON_SIZE: u32 = 64;

wrap_download_image_callback! {
    struct IconReady {
        page: Rc<Page>,
        address: String,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(&self, _address: Option<&CefString>, _status: c_int, image: Option<&mut Image>) {
            let Some(png) = image.and_then(|image| png(image)) else { return };
            self.page.tell(PageTell::IconPicture { address: self.address.clone(), png });
        }
    }
}

wrap_load_handler! {
    struct Loading {
        page: Rc<Page>,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            _browser: Option<&mut Browser>,
            is_loading: c_int,
            can_go_back: c_int,
            can_go_forward: c_int,
        ) {
            self.page.tell(PageTell::Loading { loading: is_loading == 1, back: can_go_back == 1, forward: can_go_forward == 1 });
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
                self.page.tell(PageTell::LoadFailed { address: text(failed_url), reason: text(error_text) });
            }
        }
    }
}

wrap_request_handler! {
    struct Requests {
        page: Rc<Page>,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: c_int,
            is_redirect: c_int,
        ) -> c_int {
            let Some(request) = request else { return 0 };
            let address = CefString::from(&request.url()).to_string();
            let is_own = matches!(self.page.kind, Kind::Tools(_)) && address.starts_with("devtools:");
            let is_refused = !is_own && !is_from_the_web(&address);
            if is_redirect == 0 && frame.is_some_and(|frame| frame.is_main() == 1) {
                self.page.tell(PageTell::Leaves { address });
            }
            is_refused.into()
        }

        /// A click that asks for another tab.
        fn on_open_urlfrom_tab(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: c_int,
        ) -> c_int {
            self.page.tell(PageTell::WantsPage { address: text(target_url) });
            1
        }

        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: c_int,
            _error_string: Option<&CefString>,
        ) {
            self.page.tell(PageTell::PageCrashed { reason: format!("{status:?}, code {error_code}") });
        }
    }
}

// Paseo gives pages no permission that has to be asked for. Copying and the whole screen need none.
wrap_permission_handler! {
    struct NoPermissions {}

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _requesting_origin: Option<&CefString>,
            _requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> c_int {
            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }

        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            _prompt_id: u64,
            _requesting_origin: Option<&CefString>,
            _requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> c_int {
            if let Some(callback) = callback {
                callback.cont(PermissionRequestResult::DENY);
            }
            1
        }
    }
}

wrap_keyboard_handler! {
    struct Keyboard {
        page: Rc<Page>,
    }

    impl KeyboardHandler {
        fn on_key_event(&self, _browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: SystemEvent<'_>) -> c_int {
            let Some(event) = event else { return 0 };
            if matches!(event.type_, KeyEventType::RAWKEYDOWN | KeyEventType::KEYDOWN)
                && let Some(Pressed { key, repeated, held }) = self.page.pressed(event.windows_key_code)
            {
                self.page.tell(PageTell::KeyUnused { key, repeated, held, writes: event.focus_on_editable_field == 1 });
            }
            0
        }
    }
}
