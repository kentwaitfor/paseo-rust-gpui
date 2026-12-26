//! How far the updates of providers' programs came.

use paseo_protocol::DaemonFrame;

use super::Outbox;
use crate::connections::program_requests;
use crate::connections::server_info::session;
use crate::program_updates::UpdateNews;

/// The updates of one provider's program that a client follows.
pub struct WantedProgram {
    pub subscription: String,
    provider: String,
    /// The number of the last news that it has.
    told: u64,
}

impl Outbox {
    pub fn follow_program(&self, subscription: String, provider: String, told: u64) {
        self.wanted().programs.push(WantedProgram {
            subscription,
            provider,
            told,
        });
    }

    pub(super) fn program(&self, news: &UpdateNews) -> Vec<DaemonFrame> {
        let wanted = self.wanted();
        let followers = wanted.programs.iter();
        let followers =
            followers.filter(|one| one.provider == news.provider && one.told < news.number);
        followers
            .map(|one| session(program_requests::progress(news, one.subscription.clone())))
            .collect()
    }
}
