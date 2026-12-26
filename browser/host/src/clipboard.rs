//! What pages copy, and what the person copied elsewhere.
//!
//! Chromium has no window here, so its clipboard is not the one of the system. The app knows that one. A page that nobody
//! sees reads and writes Chromium's, because only pages can. On a Mac, Chromium uses the clipboard of the system itself.
//! There the same page is empty, and only holds what [`refused`] needs a page for.

use std::cell::{Cell, RefCell};
use std::os::raw::c_int;

use cef::*;
use paseo_browser_link::{Ask, Copied, PageAsk, PageId, Tell};
use serde_json::{Value, json};

use crate::tell::tell;
use crate::{pages, refused};

/// Only a page with an address that counts as safe may read the clipboard. No request for it leaves this program.
const ADDRESS: &str = if cfg!(target_os = "linux") {
    "https://clipboard.invalid/"
} else {
    "about:blank"
};
const PAGE: &str = include_str!("clipboard.html");

/// The number of the message that puts something there. The page has nothing else to answer.
const PUT: c_int = 2;

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State::Missing) };
    /// What pages are asked while the clipboard is not yet as the app wants it.
    static WAITING: RefCell<Vec<(PageId, PageAsk)>> = const { RefCell::new(Vec::new()) };
    static PUTS: Cell<u32> = const { Cell::new(0) };
}

#[derive(Default)]
enum State {
    #[default]
    Missing,
    Opening {
        waiting: Option<Copied>,
        answers: Option<Registration>,
    },
    Ready {
        browser: Browser,
        _answers: Option<Registration>,
    },
}

/// Opens the page for it. Until then, what the app puts there waits.
pub fn open() {
    let window = WindowInfo {
        windowless_rendering_enabled: 1,
        ..Default::default()
    };
    if cfg!(target_os = "linux")
        && let Some(profile) = request_context_get_global_context()
    {
        let (kind, answer) = (
            ContentSettingTypes::CLIPBOARD_READ_WRITE,
            ContentSettingValues::ALLOW,
        );
        profile.set_content_setting(Some(&ADDRESS.into()), Some(&ADDRESS.into()), kind, answer);
    }
    // Nobody looks at it.
    let settings = BrowserSettings {
        windowless_frame_rate: 1,
        ..Default::default()
    };
    let opened = browser_host_create_browser(
        Some(&window),
        Some(&mut Clipboard::new()),
        Some(&ADDRESS.into()),
        Some(&settings),
        None,
        None,
    );
    if opened == 1 {
        STATE.set(State::Opening {
            waiting: None,
            answers: None,
        });
    }
}

/// Closes it. Gives whether there was one. While it opens, it closes later.
pub fn close() -> bool {
    // Chromium may close it at once, and calls back then. So the state may not be held.
    let browser = STATE.with_borrow(|state| match state {
        State::Missing => None,
        State::Opening { .. } => Some(None),
        State::Ready { browser, .. } => Some(Some(browser.clone())),
    });
    if let Some(host) = browser.iter().flatten().find_map(Browser::host) {
        host.close_browser(1);
    }
    browser.is_some()
}

/// Has pages paste this from now on.
pub fn put(copied: Copied) {
    let message = json!({
        "id": PUT,
        "method": "Runtime.evaluate",
        "params": { "expression": format!("put({})", json!(copied)), "awaitPromise": true, "userGesture": true },
    });
    STATE.with_borrow_mut(|state| match state {
        State::Missing => {}
        State::Opening { waiting, .. } => *waiting = Some(copied),
        State::Ready { browser, .. } => {
            let sent = browser.host().is_some_and(|host| {
                host.send_dev_tools_message(Some(message.to_string().as_bytes())) == 1
            });
            if sent {
                PUTS.set(PUTS.get() + 1);
            }
        }
    });
}

/// Keeps back what a page is asked while the clipboard changes, so that it pastes the right thing.
pub fn holds(page: PageId, ask: PageAsk) -> Option<PageAsk> {
    if PUTS.get() == 0 {
        return Some(ask);
    }
    WAITING.with_borrow_mut(|waiting| waiting.push((page, ask)));
    None
}

fn is_put() {
    PUTS.set(PUTS.get().saturating_sub(1));
    if PUTS.get() == 0 {
        for (page, ask) in WAITING.take() {
            pages::perform(Ask::Page { page, ask });
        }
    }
}

wrap_client! {
    struct Clipboard {}

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(Unseen::new())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(Life::new())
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
    struct Unseen {}

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                *rect = Rect { x: 0, y: 0, width: 1, height: 1 };
            }
        }
    }
}

wrap_life_span_handler! {
    struct Life {}

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            let Some(host) = browser.host() else { return };
            let answers = host.add_dev_tools_message_observer(Some(&mut Answers::new()));
            for (id, method, params) in [
                (0, "Runtime.enable", json!({})),
                (1, "Runtime.addBinding", json!({ "name": "copied" })),
            ] {
                let message = json!({ "id": id, "method": method, "params": params });
                host.send_dev_tools_message(Some(message.to_string().as_bytes()));
            }
            refused::refuse_rest(&host);
            // Pages hear of the clipboard only while they have the keyboard. Each page here has one of its own.
            host.set_focus(1);
            STATE.with_borrow_mut(|state| {
                if let State::Opening { answers: kept, .. } = state {
                    *kept = answers;
                }
            });
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            STATE.set(State::Missing);
            PUTS.set(1);
            is_put();
            pages::leave_if_empty();
        }
    }
}

wrap_load_handler! {
    struct Loading {}

    impl LoadHandler {
        fn on_loading_state_change(&self, browser: Option<&mut Browser>, is_loading: c_int, _can_go_back: c_int, _can_go_forward: c_int) {
            let Some(browser) = browser.filter(|_| is_loading == 0) else { return };
            let (waiting, answers) = match STATE.take() {
                State::Opening { waiting, answers } => (waiting, answers),
                state => {
                    STATE.set(state);
                    return;
                }
            };
            STATE.set(State::Ready { browser: browser.clone(), _answers: answers });
            if let Some(copied) = waiting {
                put(copied);
            }
            // The program may have to leave already.
            pages::leave_soon_if_asked();
        }
    }
}

wrap_dev_tools_message_observer! {
    struct Answers {}

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            _browser: Option<&mut Browser>,
            message_id: c_int,
            _success: c_int,
            result: Option<&[u8]>,
        ) {
            if message_id == PUT {
                let answer: Value = serde_json::from_slice(result.unwrap_or_default()).unwrap_or_default();
                if let Some(failure) = answer.get("exceptionDetails") {
                    eprintln!("The clipboard does not take it: {failure}");
                }
                is_put();
            }
        }

        fn on_dev_tools_event(&self, _browser: Option<&mut Browser>, method: Option<&CefString>, params: Option<&[u8]>) {
            if method.is_none_or(|method| method.to_string() != "Runtime.bindingCalled") {
                return;
            }
            let called: Value = serde_json::from_slice(params.unwrap_or_default()).unwrap_or_default();
            let copied = called["payload"].as_str().and_then(|copied| serde_json::from_str(copied).ok());
            if let Some(copied) = copied {
                tell(&Tell::Copied { copied });
            }
        }
    }
}

wrap_request_handler! {
    struct Requests {}

    impl RequestHandler {
        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: c_int,
            _is_download: c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut c_int>,
        ) -> Option<ResourceRequestHandler> {
            Some(FromHere::new())
        }
    }
}

wrap_resource_request_handler! {
    struct FromHere {}

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            ReturnValue::CONTINUE
        }

        fn resource_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            Some(Text::new(Cell::new(0)))
        }
    }
}

wrap_resource_handler! {
    struct Text {
        read: Cell<usize>,
    }

    impl ResourceHandler {
        fn open(&self, _request: Option<&mut Request>, handle_request: Option<&mut c_int>, _callback: Option<&mut Callback>) -> c_int {
            if let Some(now) = handle_request {
                *now = 1;
            }
            1
        }

        fn response_headers(&self, response: Option<&mut Response>, response_length: Option<&mut i64>, _redirect_url: Option<&mut CefString>) {
            if let Some(response) = response {
                response.set_status(200);
                response.set_mime_type(Some(&"text/html".into()));
            }
            if let Some(length) = response_length {
                *length = PAGE.len() as i64;
            }
        }

        fn read(&self, data_out: *mut u8, bytes_to_read: c_int, bytes_read: Option<&mut c_int>, _callback: Option<&mut ResourceReadCallback>) -> c_int {
            let left = &PAGE.as_bytes()[self.read.get()..];
            let count = left.len().min(bytes_to_read.max(0) as usize);
            if count > 0 {
                // SAFETY: CEF has room for as many bytes as it asks for.
                unsafe { std::ptr::copy_nonoverlapping(left.as_ptr(), data_out, count) };
                self.read.set(self.read.get() + count);
            }
            if let Some(read) = bytes_read {
                *read = count as c_int;
            }
            (count > 0).into()
        }
    }
}
