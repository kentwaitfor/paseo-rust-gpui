//! The tools for developers.
//!
//! CEF opens them only in a window of the system. They are a page of Chromium's own, so this shows them like every other
//! page, and carries what they and the page say to each other. No port is open for that.

use std::os::raw::c_int;
use std::rc::Rc;

use cef::*;
use serde_json::{Value, json};

use crate::page::Page;

const ADDRESS: &str = "devtools://devtools/bundled/devtools_app.html";
/// The function that the tools call for each message to the page.
const SEND: &str = "sendToInspectedPage";

/// Scripts for a page have numbers from here on, and what the tools say to it begins with 1.
pub const SCRIPTS: c_int = 1 << 30;
/// What [`prepare`] says has numbers below those.
const PREPARING: c_int = 1 << 29;
/// Keys that change a text have this number. Nobody waits for the answer.
#[cfg(target_os = "macos")]
pub const KEYS: c_int = PREPARING + (1 << 28);
/// Pictures that the app asked for have numbers from here on.
pub const CAPTURES: c_int = PREPARING + (1 << 28) + 1;
/// The page is ready for the tools when it has answered this.
const LAST: c_int = 4;

fn say(host: &BrowserHost, number: c_int, method: &str, params: Value) {
    let message = json!({ "id": PREPARING + number, "method": method, "params": params });
    if host.send_dev_tools_message(Some(message.to_string().as_bytes())) != 1 {
        eprintln!("The tools do not take {method}.");
    }
}

/// Makes their page, which is empty, ready for them.
pub fn prepare(host: &BrowserHost) {
    // Chromium gives them all that they need but a page. It does so before or after this runs.
    let connect = format!(
        "{{
            const connect = (host) => {{
                if (host) host.sendMessageToBackend = (message) => globalThis.{SEND}(message);
                return host;
            }};
            let host = connect(globalThis.InspectorFrontendHost);
            Object.defineProperty(globalThis, 'InspectorFrontendHost', {{
                configurable: true,
                get: () => host,
                set: (given) => host = connect(given),
            }});
        }}"
    );
    let on_each_page = "Page.addScriptToEvaluateOnNewDocument";
    say(host, 1, "Page.enable", json!({}));
    say(host, 2, "Runtime.enable", json!({}));
    say(host, 3, "Runtime.addBinding", json!({ "name": SEND }));
    say(host, LAST, on_each_page, json!({ "source": connect }));
}

/// Loads them once their page has answered all of [`prepare`]. A page that goes on before that forgets it.
pub fn load(browser: &Browser, answered: c_int) {
    if answered == PREPARING + LAST
        && let Some(frame) = browser.main_frame()
    {
        frame.load_url(Some(&ADDRESS.into()));
    }
}

/// The message to the page that is in this event of the tools.
pub fn to_page(event: &str, params: &[u8]) -> Option<String> {
    if event != "Runtime.bindingCalled" {
        return None;
    }
    let called: Value = serde_json::from_slice(params).ok()?;
    let payload = called["payload"]
        .as_str()
        .filter(|_| called["name"] == SEND);
    payload.map(str::to_owned)
}

fn is_for_tools(message: &[u8]) -> bool {
    let id = |message: Value| message["id"].as_i64();
    serde_json::from_slice(message)
        .is_ok_and(|message| id(message).is_none_or(|id| id < PREPARING.into()))
}

// Hears all that a page says, for its tools.
wrap_dev_tools_message_observer! {
    pub struct ToTools {
        tools: Rc<Page>,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(&self, _browser: Option<&mut Browser>, message: Option<&[u8]>) -> c_int {
            let message = message.unwrap_or_default();
            if is_for_tools(message) && let Ok(message) = std::str::from_utf8(message) {
                self.tools.hear_as_tools(message);
            }
            1
        }
    }
}

/// What the tools do with a message of the page.
pub fn script(message: &str) -> String {
    format!(
        "InspectorFrontendAPI.dispatchMessage({})",
        Value::from(message)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_go_to_whom_they_are_for() {
        let called =
            br#"{"name":"sendToInspectedPage","payload":"{\"id\":1}","executionContextId":2}"#;
        assert_eq!(
            to_page("Runtime.bindingCalled", called).as_deref(),
            Some(r#"{"id":1}"#)
        );
        assert_eq!(to_page("Runtime.consoleAPICalled", called), None);
        assert!(is_for_tools(br#"{"id":7,"result":{}}"#));
        assert!(is_for_tools(
            br#"{"method":"DOM.documentUpdated","params":{}}"#
        ));
        // Of a script, and of a key.
        assert!(!is_for_tools(br#"{"id":1073741825,"result":{}}"#));
        assert!(!is_for_tools(br#"{"id":805306368,"result":{}}"#));
        assert_eq!(
            script(r#"{"a":"b"}"#),
            r#"InspectorFrontendAPI.dispatchMessage("{\"a\":\"b\"}")"#
        );
    }
}
