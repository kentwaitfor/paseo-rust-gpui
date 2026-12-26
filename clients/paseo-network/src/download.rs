//! Files that the user wants to keep.

use paseo_client::files::ReadFile;
use paseo_client::files::download::{self, MOST_CONNECTED, NotDownloaded};

#[cfg(target_family = "wasm")]
use crate::browser::Body;
use crate::client::Client;
#[cfg(not(target_family = "wasm"))]
use crate::http::Body;

/// A file that the daemon is ready to send, once and soon.
pub struct Announced {
    /// What the daemon calls it.
    pub name: Option<String>,
    from: From,
}

enum From {
    Http(String),
    /// Over a relay or a local socket there is no HTTP. The connection that is there brings it.
    Connection(Box<Connected>),
}

struct Connected {
    client: Client,
    file: ReadFile,
    size: Option<u64>,
}

/// A file on its way.
pub struct Download(Coming);

enum Coming {
    Http(Body),
    Whole(Option<Vec<u8>>),
}

impl Client {
    pub async fn announce(&self, file: &ReadFile) -> Result<Announced, NotDownloaded> {
        let answer = self.ask(download::request(file)).await?;
        let granted = download::granted(&answer.payload)?;
        Ok(Announced {
            name: granted.name,
            from: match self.address().download(&granted.token) {
                Some(address) => From::Http(address),
                None => From::Connection(Box::new(Connected {
                    client: self.clone(),
                    file: download::connected(file),
                    size: granted.size,
                })),
            },
        })
    }
}

impl Announced {
    pub async fn fetch(self) -> Result<Download, NotDownloaded> {
        let (client, file, size) = match self.from {
            From::Http(address) => {
                let body = Body::fetch(&address).await?;
                return Ok(Download(Coming::Http(body)));
            }
            From::Connection(from) => (from.client, from.file, from.size),
        };
        if size.is_some_and(|size| size > u64::from(MOST_CONNECTED)) {
            let name = self.name.unwrap_or(file.path);
            return Err(NotDownloaded::TooLarge(name));
        }
        let bytes = download::complete(client.read_file(file).await?)?;
        Ok(Download(Coming::Whole(Some(bytes))))
    }
}

impl Download {
    /// How many bytes it has, if the daemon said so.
    pub fn size(&self) -> Option<u64> {
        match &self.0 {
            Coming::Http(body) => body.size(),
            Coming::Whole(_) => None,
        }
    }

    /// The next piece, or `None` once all of it is here. A browser gives all in one piece, and so
    /// does the connection.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, NotDownloaded> {
        match &mut self.0 {
            Coming::Http(body) => body.next().await,
            Coming::Whole(bytes) => Ok(bytes.take()),
        }
    }
}
