//! Files that the user wants to keep.

use paseo_client::files::ReadFile;
use paseo_client::files::download::{self, NotDownloaded};

#[cfg(target_family = "wasm")]
use crate::browser::Body;
use crate::client::Client;
#[cfg(not(target_family = "wasm"))]
use crate::http::Body;

/// A file that the daemon is ready to send, once and soon.
pub struct Announced {
    /// What the daemon calls it.
    pub name: Option<String>,
    address: String,
}

/// A file on its way.
pub struct Download(Body);

impl Client {
    pub async fn announce(&self, file: &ReadFile) -> Result<Announced, NotDownloaded> {
        let answer = self.ask(download::request(file)).await?;
        let granted = download::granted(&answer.payload)?;
        Ok(Announced {
            name: granted.name,
            address: self.address.download(&granted.token),
        })
    }
}

impl Announced {
    pub async fn fetch(self) -> Result<Download, NotDownloaded> {
        Body::fetch(&self.address).await.map(Download)
    }
}

impl Download {
    /// How many bytes it has, if the daemon said so.
    pub fn size(&self) -> Option<u64> {
        self.0.size()
    }

    /// The next piece, or `None` once all of it is here. A browser gives all in one piece.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, NotDownloaded> {
        self.0.next().await
    }
}
