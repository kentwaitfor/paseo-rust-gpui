//! The browser's own WebSocket.

use std::time::Duration;

use js_sys::{ArrayBuffer, Function, Promise, Reflect, Uint8Array};
use paseo_client::address::Address;
use paseo_client::files::download::NotDownloaded;
use paseo_client::frames::Frame;
use paseo_client::hello::Password;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    BinaryType, CloseEvent, MessageEvent, RequestCredentials, RequestInit, RequestRedirect,
    Response, WebSocket,
};

use crate::network::{Network, Report, Reports, Socket, code_to_send, subprotocol};

pub(crate) struct Browser;

/// `None` if the browser refused to try.
pub(crate) struct BrowserSocket(Option<Listening>);

struct Listening {
    socket: WebSocket,
    _opened: Closure<dyn FnMut()>,
    _failed: Closure<dyn FnMut()>,
    _received: Closure<dyn FnMut(MessageEvent)>,
    _closed: Closure<dyn FnMut(CloseEvent)>,
}

impl Network for Browser {
    type Socket = BrowserSocket;

    fn open(
        &self,
        address: &Address,
        password: Option<&Password>,
        reports: Reports,
    ) -> BrowserSocket {
        if address.socket().is_some() {
            let reason = "A browser can't connect to a local socket";
            reports.send(Report::Failed(Some(reason.into())));
            return BrowserSocket(None);
        }
        if address.ssh().is_some() {
            let reason = "Remote SSH is only available in the desktop app.";
            reports.send(Report::Failed(Some(reason.into())));
            return BrowserSocket(None);
        }
        let socket = match subprotocol(password) {
            Some(protocol) => WebSocket::new_with_str(address.as_str(), &protocol),
            None => WebSocket::new(address.as_str()),
        };
        let socket = match socket {
            Ok(socket) => socket,
            Err(error) => {
                let reason = error.dyn_ref::<js_sys::Error>().map(js_sys::Error::message);
                reports.send(Report::Failed(reason.map(String::from)));
                return BrowserSocket(None);
            }
        };
        socket.set_binary_type(BinaryType::Arraybuffer);

        let report = |report: fn() -> Report| {
            let reports = reports.clone();
            Closure::<dyn FnMut()>::new(move || reports.send(report()))
        };
        let opened = report(|| Report::Opened);
        let failed = report(|| Report::Failed(None));
        let to = reports.clone();
        let received = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            let data = event.data();
            if let Some(text) = data.as_string() {
                to.send(Report::Received(Frame::Text(text)));
            } else if let Ok(bytes) = data.dyn_into::<ArrayBuffer>() {
                let bytes = Uint8Array::new(&bytes).to_vec();
                to.send(Report::Received(Frame::Binary(bytes)));
            }
        });
        let closed = Closure::<dyn FnMut(CloseEvent)>::new(move |event: CloseEvent| {
            reports.send(Report::Closed {
                code: Some(event.code()),
                reason: event.reason(),
            });
        });
        socket.set_onopen(Some(opened.as_ref().unchecked_ref()));
        socket.set_onerror(Some(failed.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(received.as_ref().unchecked_ref()));
        socket.set_onclose(Some(closed.as_ref().unchecked_ref()));
        BrowserSocket(Some(Listening {
            socket,
            _opened: opened,
            _failed: failed,
            _received: received,
            _closed: closed,
        }))
    }

    fn sleep(&self, time: Duration) -> impl Future<Output = ()> {
        sleep(time)
    }
}

/// The timer belongs to the page, so it also works where there is no window.
pub(crate) async fn sleep(time: Duration) {
    let wait = i32::try_from(time.as_millis()).unwrap_or(i32::MAX);
    let promise = Promise::new(&mut |resolve: Function, _| {
        let global = js_sys::global();
        let timer = Reflect::get(&global, &"setTimeout".into()).expect("every page has timers");
        let timer: Function = timer.unchecked_into();
        let _ = timer.call2(&global, &resolve, &wait.into());
    });
    let _ = JsFuture::from(promise).await;
}

impl Socket for BrowserSocket {
    fn send(&mut self, frame: Frame) {
        let Some(Listening { socket, .. }) = &self.0 else {
            return;
        };
        // It fails only if the socket is not open, and then its end is about to be reported.
        let _ = match frame {
            Frame::Text(text) => socket.send_with_str(&text),
            Frame::Binary(bytes) => socket.send_with_u8_array(&bytes),
        };
    }

    fn waiting(&self) -> usize {
        let socket = self.0.as_ref();
        socket.map_or(0, |one| one.socket.buffered_amount() as usize)
    }

    fn close(self, code: u16, reason: &str) {
        if let Some(Listening { socket, .. }) = &self.0 {
            let _ = socket.close_with_code_and_reason(code_to_send(code), reason);
        }
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.socket.set_onopen(None);
        self.socket.set_onerror(None);
        self.socket.set_onmessage(None);
        self.socket.set_onclose(None);
        // Closing a closed socket does nothing.
        let _ = self.socket.close();
    }
}

/// A file over HTTP.
pub(crate) struct Body {
    size: u64,
    all: Option<Vec<u8>>,
}

impl Body {
    /// Sends the page's cookies, as for the WebSocket, so that a proxy lets it through. It follows no
    /// redirects. They would lead to the page of a proxy, and not to the file.
    pub(crate) async fn fetch(address: &str) -> Result<Self, NotDownloaded> {
        let how = RequestInit::new();
        how.set_credentials(RequestCredentials::Include);
        how.set_redirect(RequestRedirect::Error);
        let window = web_sys::window().ok_or(NotDownloaded::Lost)?;
        let answer = finish(window.fetch_with_str_and_init(address, &how)).await?;
        let answer: Response = answer.dyn_into().map_err(|_| NotDownloaded::Lost)?;
        if !answer.ok() {
            return Err(NotDownloaded::Status(answer.status()));
        }
        let bytes = finish(answer.array_buffer().map_err(|_| NotDownloaded::Lost)?).await?;
        let all = Uint8Array::new(&bytes).to_vec();
        Ok(Self {
            size: all.len() as u64,
            all: Some(all),
        })
    }

    pub(crate) fn size(&self) -> Option<u64> {
        Some(self.size)
    }

    pub(crate) async fn next(&mut self) -> Result<Option<Vec<u8>>, NotDownloaded> {
        Ok(self.all.take())
    }
}

async fn finish(promise: Promise) -> Result<JsValue, NotDownloaded> {
    let done = JsFuture::from(promise).await;
    done.map_err(|_| NotDownloaded::Lost)
}
