//! What a code host knows about a pull request and its checks beyond their state.

use paseo_core::pull_requests::{Access, CheckDetails, NoTimeline, Timeline};
use paseo_core::remotes::Repository;

use super::acting::{NotActed, There};
use super::{CodeHosts, no_access};
use crate::adapters::github::Failure;

/// What makes a question about a check the same one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AskedCheck {
    pub folder: String,
    /// The repository, as the client names it.
    pub repository: String,
    pub run: i64,
    pub workflow_run: Option<i64>,
}

impl CodeHosts {
    /// Fails if the user is not signed in there.
    pub async fn sign_in(&self, there: &There) -> Result<(), Access> {
        let signed_in = self.github.sign_in(&there.0, false).await;
        // As in Paseo, every other failure counts as a sign-in that is missing.
        signed_in.map_err(|failure| no_access(&failure).unwrap_or(Access::SignedOut))
    }

    /// As in Paseo, that there is no answer counts for a while, too, and the repository makes no difference then.
    pub async fn timeline(
        &self,
        there: &There,
        repository: &Repository,
        number: u64,
    ) -> Result<Timeline, NoTimeline> {
        let key = (there.0.folder.clone(), number);
        let ask = async || {
            let timeline = self.github.timeline(&there.0, repository, number).await;
            Ok::<_, std::convert::Infallible>(timeline)
        };
        let Ok(timeline) = self.timelines.get(key, ask).await;
        timeline
    }

    pub async fn check(&self, there: &There, asked: AskedCheck) -> Result<CheckDetails, NotActed> {
        let (repository, run, workflow_run) =
            (asked.repository.clone(), asked.run, asked.workflow_run);
        let ask = async || {
            let check = self.github.check(&there.0, &repository, run, workflow_run);
            check.await
        };
        let check: Result<_, Failure> = self.checks.get(asked, ask).await;
        Ok(check?)
    }

    pub(super) fn forget_details(&self, folder: &str) {
        self.timelines.forget(|(one, _)| one == folder);
        self.offers.forget(|(one, _)| one == folder);
        self.checks.forget(|asked| asked.folder == folder);
        self.searches.forget(|asked| asked.folder == folder);
    }
}
