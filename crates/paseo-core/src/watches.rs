//! Pull requests that agents watch, and the news about them that agents get.
//!
//! News is collected for a while, so that one message can tell of all of it. A change here only counts once it is saved,
//! so callers change a copy, save it, and use it from then on.

use std::time::Duration;

use serde::{Deserialize, Serialize};

mod news;
mod snapshot;

pub use news::text;
pub use snapshot::{Activity, ActivityKind, Check, CheckState, Snapshot, State, Status};

/// How long news is collected. It counts from the first piece.
const COLLECTED: Duration = Duration::from_secs(30);

/// An agent that watches a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watcher {
    #[serde(rename = "agentId")]
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    /// What stops exactly this watch, and not a later one of the same agent. It is another one after a restart.
    #[serde(skip)]
    pub token: String,
}

/// A pull request, with what the agents that watch it know already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watched {
    /// Paseo's name for the kind of code host. An older Paseo did not save it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forge: Option<String>,
    /// As the code host writes it.
    pub url: String,
    #[serde(rename = "snapshot")]
    pub status: Status,
    /// The ids of what people did.
    #[serde(rename = "seenActivity")]
    pub seen: Vec<String>,
    /// When each of it was last changed.
    #[serde(
        rename = "activityUpdatedAt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub revisions: Option<serde_json::Map<String, serde_json::Value>>,
    pub watchers: Vec<Watcher>,
}

/// News that agents do not have yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Digest {
    pub id: String,
    pub recipients: Vec<Recipient>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipient {
    #[serde(rename = "agentId")]
    pub agent: String,
    pub events: Vec<String>,
}

impl Digest {
    /// The name of the message for one of the agents. It stays the same when the message is sent again.
    pub fn message(&self, agent: &str) -> String {
        format!("change-request-digest:{}:{agent}", self.id)
    }
}

/// News about one pull request, until it is time to send it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    digest: Digest,
    /// Since the same start as all other times here.
    due: Duration,
    /// What to save with it if nobody watches the pull request any more.
    about: Watched,
}

/// What is saved for each pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    #[serde(flatten)]
    pub watched: Watched,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_digest: Option<Digest>,
}

/// All pull requests that somebody watches, and all news that nobody has yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Watches {
    watched: Vec<Watched>,
    /// Those on code hosts of a kind that this daemon cannot watch. They are kept for one that can.
    unknown: Vec<Watched>,
    pending: Vec<Pending>,
}

impl Watches {
    pub fn all(&self) -> &[Watched] {
        &self.watched
    }

    pub fn get(&self, url: &str) -> Option<&Watched> {
        self.watched.iter().find(|one| one.url == url)
    }

    /// Takes a pull request over from an earlier daemon, with agents that are still there.
    pub fn restore(&mut self, watched: Watched, is_known: bool) {
        match is_known {
            true => self.watched.push(watched),
            false => self.unknown.push(watched),
        }
    }

    /// Takes over news that an earlier daemon could not send, for another try.
    pub fn restore_digest(&mut self, about: &Watched, digest: Digest, now: Duration) {
        self.pending.push(Pending {
            digest,
            due: now + COLLECTED,
            about: without_watchers(about),
        });
    }

    /// The agent watches a pull request from now on. `first` is what the code host said, if nobody watched it before.
    pub fn watch(&mut self, forge: &str, url: &str, first: Option<Snapshot>, watcher: Watcher) {
        if let Some(known) = self.watched.iter_mut().find(|one| one.url == url) {
            if !known.watchers.iter().any(|one| one.agent == watcher.agent) {
                known.watchers.push(watcher);
            }
        } else if let Some(Snapshot { status, activity }) = first {
            self.watched.push(Watched {
                forge: Some(forge.to_owned()),
                url: url.to_owned(),
                status,
                seen: activity.iter().map(|one| one.id.clone()).collect(),
                revisions: Some(news::revisions(&activity)),
                watchers: vec![watcher],
            });
        }
    }

    /// Whether news about this pull request should have gone by now.
    pub fn is_overdue(&self, url: &str, now: Duration) -> bool {
        let mut pending = self.pending.iter();
        pending.any(|one| one.about.url == url && one.due <= now)
    }

    /// Takes over what the code host says now. `is_late` is for news that should have gone before this: what is new does
    /// not wait less because of it. `id` makes a name for a new digest.
    pub fn see(
        &mut self,
        url: &str,
        next: &Snapshot,
        is_late: bool,
        now: Duration,
        id: impl FnOnce() -> String,
    ) {
        let Some(at) = self.watched.iter().position(|one| one.url == url) else {
            return;
        };
        let known = &mut self.watched[at];
        let events = known.take_over(next);
        if events.is_empty() {
            return;
        }
        let watchers = match next.status.state {
            State::Open => known.watchers.clone(),
            State::Closed | State::Merged => std::mem::take(&mut known.watchers),
        };
        let about = without_watchers(known);
        if known.watchers.is_empty() {
            self.watched.remove(at);
        }
        let earlier = self.pending.iter().position(|one| one.about.url == url);
        let pending = match earlier {
            Some(earlier) => {
                let pending = &mut self.pending[earlier];
                pending.about = about;
                if is_late {
                    pending.digest.id = id();
                    pending.due = now + COLLECTED;
                }
                pending
            }
            None => self.pending.push_mut(Pending {
                digest: Digest {
                    id: id(),
                    recipients: vec![],
                },
                due: now + COLLECTED,
                about,
            }),
        };
        let recipients = &mut pending.digest.recipients;
        for Watcher { agent, .. } in watchers {
            match recipients.iter_mut().find(|one| one.agent == agent) {
                Some(known) => known.events.extend(events.iter().cloned()),
                None => recipients.push(Recipient {
                    agent,
                    events: events.clone(),
                }),
            }
        }
    }

    /// When the next news goes.
    pub fn next(&self) -> Option<Duration> {
        self.pending.iter().map(|one| one.due).min()
    }

    /// The pull requests with news that should go now. Without a time, that is all of them.
    pub fn due(&self, now: Option<Duration>) -> Vec<String> {
        let mut pending = self.pending.iter();
        let is_due = |one: &&Pending| now.is_none_or(|now| one.due <= now);
        let due = pending.by_ref().filter(is_due);
        due.map(|one| one.about.url.clone()).collect()
    }

    pub fn digest(&self, url: &str) -> Option<&Digest> {
        let mut pending = self.pending.iter();
        pending
            .find(|one| one.about.url == url)
            .map(|one| &one.digest)
    }

    /// The news about a pull request went to its agents, except for these.
    pub fn sent(&mut self, url: &str, failed: Vec<Recipient>, now: Duration, id: String) {
        let Some(at) = self.pending.iter().position(|one| one.about.url == url) else {
            return;
        };
        if failed.is_empty() {
            self.pending.remove(at);
            return;
        }
        let pending = &mut self.pending[at];
        if failed.len() < pending.digest.recipients.len() {
            // The others have a message of this name, and later news must not come with the same one.
            pending.digest.id = id;
        }
        pending.digest.recipients = failed;
        pending.due = now + COLLECTED;
    }

    /// The agent does not watch these pull requests any more, and gets no news about them. Returns the first one for which
    /// that makes a difference.
    pub fn leave(&mut self, agent: &str, is_meant: impl Fn(&str) -> bool) -> Option<String> {
        let mut left = None;
        self.watched.retain_mut(|one| {
            if is_meant(&one.url) {
                let before = one.watchers.len();
                one.watchers.retain(|watcher| watcher.agent != agent);
                if one.watchers.len() < before {
                    left.get_or_insert_with(|| one.url.clone());
                }
            }
            !one.watchers.is_empty()
        });
        self.pending.retain_mut(|one| {
            if is_meant(&one.about.url) {
                let recipients = &mut one.digest.recipients;
                let before = recipients.len();
                recipients.retain(|recipient| recipient.agent != agent);
                if recipients.len() < before {
                    left.get_or_insert_with(|| one.about.url.clone());
                }
            }
            !one.digest.recipients.is_empty()
        });
        left
    }

    /// What to save, in the form in which Paseo does it.
    pub fn saved(&self) -> Vec<Saved> {
        let with_news = |watched: &Watched| Saved {
            watched: watched.clone(),
            pending_digest: self.digest(&watched.url).cloned(),
        };
        let watched = self.watched.iter().chain(&self.unknown);
        let mut saved: Vec<_> = watched.map(with_news).collect();
        for one in &self.pending {
            if !saved.iter().any(|known| known.watched.url == one.about.url) {
                saved.push(with_news(&one.about));
            }
        }
        saved
    }
}

fn without_watchers(watched: &Watched) -> Watched {
    Watched {
        watchers: vec![],
        ..watched.clone()
    }
}

#[cfg(test)]
mod tests;
