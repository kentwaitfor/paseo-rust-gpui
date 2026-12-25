//! The branches of pull requests.

use paseo_core::git::Offered;
use paseo_core::remotes::HostKind;

use super::acting::There;
use super::{CodeHosts, Failure, Place};
use crate::adapters::git;

impl There {
    /// github.com itself, for whoever runs `gh` in a folder that has no code host.
    pub fn github(folder: &str) -> Self {
        Self {
            place: Place {
                kind: HostKind::GitHub,
                folder: folder.to_owned(),
                host: None,
                origin: None,
            },
        }
    }
}

impl CodeHosts {
    pub async fn offered(&self, there: &There, number: u64) -> Result<Offered, Failure> {
        let remotes = git::remotes(&there.place.folder).await;
        let host = self.at(there);
        host.offered(&there.place, number, &remotes).await
    }
}
