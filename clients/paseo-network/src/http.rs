//! Files over HTTP, on Mac, Linux and iOS.

use http_body_util::{BodyExt, Empty};
use hyper::body::{Body as _, Bytes, Incoming};
use hyper::client::conn::http1;
use hyper::header::{ACCEPT, HOST};
use hyper::{Request, Uri};
use hyper_util::rt::TokioIo;
use paseo_client::files::download::NotDownloaded;
use tokio::task::JoinHandle;

use crate::native::connect_to;

pub(crate) struct Body {
    size: Option<u64>,
    incoming: Incoming,
    connection: JoinHandle<()>,
}

impl Drop for Body {
    fn drop(&mut self) {
        self.connection.abort();
    }
}

impl Body {
    /// It follows no redirects. They would lead to the page of a proxy, and not to the file.
    pub(crate) async fn fetch(address: &str) -> Result<Self, NotDownloaded> {
        let lost = |_| NotDownloaded::Lost;
        let uri: Uri = address.parse().map_err(|_| NotDownloaded::Lost)?;
        let host = uri.authority().ok_or(NotDownloaded::Lost)?.to_string();
        let path = uri.path_and_query().map_or("/", |path| path.as_str());
        let request = Request::get(path)
            .header(HOST, host)
            .header(ACCEPT, "*/*")
            .body(Empty::<Bytes>::new())
            .map_err(|_| NotDownloaded::Lost)?;

        let stream = connect_to(&uri).await.map_err(|_| NotDownloaded::Lost)?;
        let (mut sender, connection) =
            http1::handshake(TokioIo::new(stream)).await.map_err(lost)?;
        let connection = tokio::spawn(async move {
            // Whoever reads the file hears of it too.
            let _ = connection.await;
        });
        let answer = sender.send_request(request).await;
        let answer = match answer {
            Ok(answer) if answer.status().is_success() => answer,
            other => {
                connection.abort();
                return Err(other.map_or(NotDownloaded::Lost, |answer| {
                    NotDownloaded::Status(answer.status().as_u16())
                }));
            }
        };
        let incoming = answer.into_body();
        Ok(Self {
            size: incoming.size_hint().exact(),
            incoming,
            connection,
        })
    }

    pub(crate) fn size(&self) -> Option<u64> {
        self.size
    }

    pub(crate) async fn next(&mut self) -> Result<Option<Vec<u8>>, NotDownloaded> {
        while let Some(frame) = self.incoming.frame().await {
            let frame = frame.map_err(|_| NotDownloaded::Lost)?;
            if let Ok(bytes) = frame.into_data() {
                return Ok(Some(bytes.into()));
            }
        }
        Ok(None)
    }
}
