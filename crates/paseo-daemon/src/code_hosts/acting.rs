//! What the user can do on a code host.

use paseo_core::pull_requests::{Allowed, NewRequest};
use paseo_core::remotes::Address;

use super::{CodeHosts, place};
use crate::adapters::git::Report;
use crate::adapters::github::{Failure, Opened, Place};

/// Why something was not done on a code host.
#[derive(Debug, thiserror::Error)]
pub enum NotActed {
    #[error("No supported forge remote is configured for {0}")]
    NoHost(String),
    #[error(transparent)]
    Failed(#[from] Failure),
}

/// A repository on a host that we know.
pub struct There(Place);

impl CodeHosts {
    /// Where the repository of a folder is. `named` is what the client calls the folder.
    pub async fn find(
        &self,
        folder: &str,
        report: Option<&Report>,
        named: &str,
    ) -> Result<There, NotActed> {
        let no_host = || NotActed::NoHost(named.to_owned());
        let remote = report.and_then(|report| report.remote.as_deref());
        let address = remote.and_then(Address::read).ok_or_else(no_host)?;
        let host = self.github_at(&address).await.ok_or_else(no_host)?;
        Ok(There(place(folder, &address, host)))
    }

    /// Opens a pull request for a branch that is at `origin`.
    pub async fn open(&self, there: &There, new: &NewRequest) -> Result<Opened, NotActed> {
        Ok(self.github.open(&there.0, new).await?)
    }

    pub async fn act(&self, there: &There, allowed: Allowed) -> Result<(), NotActed> {
        Ok(self.github.act(&there.0, allowed).await?)
    }
}
