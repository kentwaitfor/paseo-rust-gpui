//! What a code host knows about a pull request and its checks beyond their state.

use paseo_core::pull_requests::{Access, CheckDetails, NoTimeline, Timeline};
use paseo_core::remotes::Repository;

use super::acting::{NotActed, There};
use super::{AskedCheck, CodeHosts};

impl CodeHosts {
    /// Fails if the user is not signed in there, with the reason if there is one to tell.
    pub async fn sign_in(&self, there: &There) -> Result<(), Option<Access>> {
        self.at(there).sign_in(&there.place).await
    }

    pub async fn timeline(
        &self,
        there: &There,
        repository: &Repository,
        number: u64,
    ) -> Result<Timeline, NoTimeline> {
        let host = self.at(there);
        host.timeline(&there.place, repository, number).await
    }

    pub async fn check(&self, there: &There, asked: &AskedCheck) -> Result<CheckDetails, NotActed> {
        Ok(self.at(there).check(&there.place, asked).await?)
    }
}
