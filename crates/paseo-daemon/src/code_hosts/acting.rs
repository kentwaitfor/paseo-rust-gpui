//! What the user can do on a code host.

use paseo_core::pull_requests::{Allowed, NewRequest};
use paseo_core::remotes::{Address, HostKind};
use tokio::time::Instant;

use super::{CodeHost, CodeHosts, Failure, Opened, Place, REMEMBERED, locked};
use crate::adapters::git::Report;

/// Why something was not done on a code host.
#[derive(Debug, thiserror::Error)]
pub enum NotActed {
    #[error("No supported forge remote is configured for {0}")]
    NoHost(String),
    #[error(transparent)]
    Failed(#[from] Failure),
}

/// A repository on a host that we know.
pub struct There {
    pub(super) kind: HostKind,
    pub(super) place: Place,
}

impl There {
    pub fn kind(&self) -> HostKind {
        self.kind
    }
}

impl CodeHosts {
    pub(super) fn at(&self, there: &There) -> &dyn CodeHost {
        self.kind(there.kind)
    }

    /// Where the repository of a folder is. `named` is what the client calls the folder.
    pub async fn find(
        &self,
        folder: &str,
        report: Option<&Report>,
        named: &str,
    ) -> Result<There, NotActed> {
        let no_host = || NotActed::NoHost(named.to_owned());
        let now = report.and_then(|report| report.remote.clone());
        let remote = self.remembered(folder, now.clone());
        let address = remote.as_deref().and_then(Address::read);
        let address = address.ok_or_else(no_host)?;
        let server = self.server_at(&address).await.ok_or_else(no_host)?;
        let mut place = server.place(folder, address);
        place.origin = now.as_deref().and_then(Address::read);
        Ok(There {
            kind: server.kind,
            place,
        })
    }

    fn remembered(&self, folder: &str, now: Option<String>) -> Option<String> {
        let mut addresses = locked(&self.addresses);
        addresses.retain(|_, (_, at)| at.elapsed() < REMEMBERED);
        let new = || (now, Instant::now());
        let (address, _) = addresses.entry(folder.to_owned()).or_insert_with(new);
        address.clone()
    }

    /// Something was done in a folder, so its address can be another one.
    pub fn forget(&self, folder: &str) {
        locked(&self.addresses).remove(folder);
        for kind in HostKind::ALL {
            self.kind(kind).forget(folder);
        }
    }

    /// The repository was read again, because something happened there.
    pub fn notice(&self, folder: &str, report: &Report) {
        let is_other = |(address, _): &(Option<String>, Instant)| *address != report.remote;
        if locked(&self.addresses).get(folder).is_some_and(is_other) {
            self.forget(folder);
        }
    }

    /// Opens a pull request for a branch that is at `origin`.
    pub async fn open(&self, there: &There, new: &NewRequest) -> Result<Opened, NotActed> {
        Ok(self.at(there).open(&there.place, new).await?)
    }

    pub async fn act(&self, there: &There, allowed: Allowed) -> Result<(), NotActed> {
        Ok(self.at(there).act(&there.place, allowed).await?)
    }
}
