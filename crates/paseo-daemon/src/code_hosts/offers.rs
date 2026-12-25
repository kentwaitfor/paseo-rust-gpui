//! The branches of pull requests.

use paseo_core::git::Offered;
use paseo_core::remotes::Address;

use super::CodeHosts;
use super::acting::There;
use crate::adapters::git;
use crate::adapters::github::{Failure, Place};

impl There {
    /// github.com itself, for whoever runs `gh` in a folder that has no code host.
    pub fn github(folder: &str) -> Self {
        Self(Place {
            folder: folder.to_owned(),
            host: None,
            origin: None,
        })
    }
}

impl CodeHosts {
    /// A fork has pull requests of its own with the same numbers, so only remotes of the right repository count. Without
    /// one, those with the usual names have to do.
    pub async fn offered(&self, there: &There, number: u64) -> Result<Offered, Failure> {
        let folder = &there.0.folder;
        let ask = async || {
            let (offered, wanted) = self.github.offered(&there.0, number).await?;
            let is_there = |address: &str| {
                let address = Address::read(address);
                let repository = address.and_then(|address| address.repository());
                repository.is_some_and(|repository| repository.is(&wanted))
            };
            let remotes = git::remotes(folder).await.into_iter();
            let remotes = remotes.filter(|(_, address)| is_there(address));
            let mut remotes: Vec<String> = remotes.map(|(name, _)| name).collect();
            if remotes.is_empty() {
                remotes = ["origin", "upstream"].map(str::to_owned).into();
            }
            Ok(Offered { remotes, ..offered })
        };
        self.offers.get((folder.clone(), number), ask).await
    }
}
