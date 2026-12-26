//! Loads files from the web.

/// Why there is no file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    #[error("This is no address of the web.")]
    Address,
    #[error("The address leads from one to the next without an end.")]
    Redirects,
    #[error("The file is too large.")]
    TooLarge,
    #[error("The server does not answer.")]
    TimedOut,
    #[error("{0}")]
    Failed(String),
}

/// What a server answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reply {
    pub(crate) status: u16,
    /// The type of the file, as the server wrote it, or nothing.
    pub(crate) kind: String,
    /// `None` if there are more than wanted.
    pub(crate) bytes: Option<Vec<u8>>,
}

#[cfg(not(target_family = "wasm"))]
pub(crate) use native::fetch;
#[cfg(not(target_family = "wasm"))]
pub use native::load;

#[cfg(target_family = "wasm")]
pub(crate) use browser::fetch;
#[cfg(target_family = "wasm")]
pub use browser::load;

#[cfg(not(target_family = "wasm"))]
mod native {
    use std::time::Duration;

    use http_body_util::{BodyExt, Empty};
    use hyper::body::{Bytes, Incoming};
    use hyper::client::conn::http1;
    use hyper::header::{ACCEPT, CONTENT_LENGTH, CONTENT_TYPE, HOST, LOCATION, USER_AGENT};
    use hyper::{Request, Response};
    use hyper_util::rt::TokioIo;
    use tokio::time::timeout;
    use url::{Position, Url};

    use super::{LoadError, Reply};
    use crate::native::reach;

    /// As many as browsers follow.
    const MOST_REDIRECTS: usize = 20;
    /// Much more than any picture that can be shown.
    const LARGEST: usize = 64 * 1024 * 1024;
    /// How long a server may say nothing.
    const PATIENCE: Duration = Duration::from_secs(30);
    /// Some sites refuse whoever gives no name.
    const NAME: &str = concat!("Paseo/", env!("CARGO_PKG_VERSION"));
    const PICTURES: &str = "image/*,*/*;q=0.8";
    const ANYTHING: &str = "*/*";

    /// Loads what is at an address with `http:` or `https:`, on the Tokio runtime around the call.
    /// As for a picture in a browser, it does not matter whether the server calls it an error.
    pub fn load(address: &str) -> impl Future<Output = Result<Vec<u8>, LoadError>> + use<> {
        let address = address.to_owned();
        let loading = tokio::spawn(async move {
            let response = follow(&address, PICTURES).await?;
            read(response.into_body(), LARGEST).await
        });
        async { loading.await.unwrap_or_else(|why| Err(failed(why))) }
    }

    /// Like [`load`], but tells what the server says about the file. It has at most this many bytes.
    pub(crate) fn fetch(
        address: &str,
        most: usize,
    ) -> impl Future<Output = Result<Reply, LoadError>> + use<> {
        let address = address.to_owned();
        let loading = tokio::spawn(async move {
            let response = follow(&address, ANYTHING).await?;
            let told = |name| response.headers().get(name)?.to_str().ok();
            let length = told(CONTENT_LENGTH).and_then(|length| length.parse::<usize>().ok());
            let (status, kind) = (response.status().as_u16(), told(CONTENT_TYPE));
            let kind = kind.unwrap_or_default().to_owned();
            let bytes = if length.is_some_and(|length| length > most) {
                None
            } else {
                match read(response.into_body(), most).await {
                    Err(LoadError::TooLarge) => None,
                    bytes => Some(bytes?),
                }
            };
            Ok(Reply {
                status,
                kind,
                bytes,
            })
        });
        async { loading.await.unwrap_or_else(|why| Err(failed(why))) }
    }

    fn failed(why: impl std::fmt::Display) -> LoadError {
        LoadError::Failed(why.to_string())
    }

    async fn follow(address: &str, accepts: &str) -> Result<Response<Incoming>, LoadError> {
        let mut url = Url::parse(address).map_err(|_| LoadError::Address)?;
        for _ in 0..=MOST_REDIRECTS {
            let response = timeout(PATIENCE, ask(&url, accepts)).await;
            let response = response.map_err(|_| LoadError::TimedOut)??;
            match target(&url, &response)? {
                Some(next) => url = next,
                None => return Ok(response),
            }
        }
        Err(LoadError::Redirects)
    }

    /// Where the server sends us instead.
    fn target(url: &Url, response: &Response<Incoming>) -> Result<Option<Url>, LoadError> {
        if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok(None);
        }
        let Some(target) = response.headers().get(LOCATION) else {
            return Ok(None);
        };
        let target = std::str::from_utf8(target.as_bytes()).map_err(failed)?;
        url.join(target).map(Some).map_err(failed)
    }

    async fn ask(url: &Url, accepts: &str) -> Result<Response<Incoming>, LoadError> {
        // Browsers don't sign in for a picture either.
        let signs_in = !url.username().is_empty() || url.password().is_some();
        let (host, port) = match (url.host_str(), url.port_or_known_default()) {
            (Some(host), Some(port)) if is_web(url) && !signs_in => (host, port),
            _ => return Err(LoadError::Address),
        };
        let host = host.trim_matches(['[', ']']).to_owned();
        let stream = reach(host, port, url.scheme() == "https").await;
        let stream = TokioIo::new(stream.map_err(failed)?);
        let (mut sender, connection) = http1::handshake(stream).await.map_err(failed)?;
        // It ends with the answer.
        tokio::spawn(connection);
        let request = Request::get(&url[Position::BeforePath..Position::AfterQuery])
            .header(HOST, &url[Position::BeforeHost..Position::AfterPort])
            .header(USER_AGENT, NAME)
            .header(ACCEPT, accepts)
            .body(Empty::<Bytes>::new());
        let request = request.map_err(failed)?;
        sender.send_request(request).await.map_err(failed)
    }

    fn is_web(url: &Url) -> bool {
        matches!(url.scheme(), "http" | "https")
    }

    async fn read(mut body: Incoming, most: usize) -> Result<Vec<u8>, LoadError> {
        let mut bytes = Vec::new();
        loop {
            let frame = timeout(PATIENCE, body.frame()).await;
            let Some(frame) = frame.map_err(|_| LoadError::TimedOut)? else {
                return Ok(bytes);
            };
            if let Ok(piece) = frame.map_err(failed)?.into_data() {
                bytes.extend_from_slice(&piece);
            }
            if bytes.len() > most {
                return Err(LoadError::TooLarge);
            }
        }
    }
}

#[cfg(target_family = "wasm")]
mod browser {
    use js_sys::Uint8Array;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;
    use web_sys::Response;

    use super::{LoadError, Reply};

    /// Loads what is at an address with `http:` or `https:`. Unlike the picture of a page, its site
    /// has to allow that other sites read it.
    pub fn load(address: &str) -> impl Future<Output = Result<Vec<u8>, LoadError>> + use<> {
        let address = address.to_owned();
        async move { read(&address).await.map_err(|why| failed(&why)) }
    }

    /// Like [`load`], but tells what the server says about the file. It has at most this many bytes.
    pub(crate) async fn fetch(address: &str, most: usize) -> Result<Reply, LoadError> {
        reply(address, most).await.map_err(|why| failed(&why))
    }

    async fn reply(address: &str, most: usize) -> Result<Reply, JsValue> {
        let response = respond(address).await?;
        let kind = response.headers().get("content-type")?;
        let bytes = bytes_of(&response).await?;
        Ok(Reply {
            status: response.status(),
            kind: kind.unwrap_or_default(),
            bytes: Some(bytes).filter(|bytes| bytes.len() <= most),
        })
    }

    fn failed(why: &JsValue) -> LoadError {
        let error = why.dyn_ref::<js_sys::Error>();
        let message = error.map(|error| String::from(error.message()));
        LoadError::Failed(message.unwrap_or_default())
    }

    async fn read(address: &str) -> Result<Vec<u8>, JsValue> {
        bytes_of(&respond(address).await?).await
    }

    async fn respond(address: &str) -> Result<Response, JsValue> {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let response = JsFuture::from(window.fetch_with_str(address)).await?;
        response.dyn_into()
    }

    async fn bytes_of(response: &Response) -> Result<Vec<u8>, JsValue> {
        let bytes = response.array_buffer()?;
        Ok(Uint8Array::new(&JsFuture::from(bytes).await?).to_vec())
    }
}
