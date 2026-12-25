//! Asks GitHub through the user's own `gh`. It handles the sign-in, and its tokens stay with it.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use paseo_core::remotes::Repository;

use super::program::Launch;

mod acting;
mod batch;
mod checks;
mod command;
mod finding;
mod offered;
mod pictures;
mod reading;
mod repositories;
mod tickets;
mod writing;

pub use acting::Opened;
pub use batch::Wanted;
pub use command::Failure;
use command::{Call, Failure::HostUnclear};
pub use repositories::Hosted;

/// How long a sign-in counts without asking again.
const FRESH: Duration = Duration::from_secs(30);
/// For a question that only finds out what a host is.
const SHORT: Duration = Duration::from_secs(10);

pub struct GitHub {
    program: Launch,
    /// When the sign-in on a host was last seen to work.
    signed_in: Mutex<HashMap<String, Instant>>,
    memory: batch::Memory,
    logs: checks::Logs,
}

/// A repository on GitHub, and the user's copy of it.
#[derive(Debug, Clone)]
pub struct Place {
    pub folder: String,
    /// Where a company has a GitHub of its own. `None` is github.com.
    pub host: Option<String>,
    /// What `origin` names.
    pub origin: Option<Repository>,
}

impl Default for GitHub {
    fn default() -> Self {
        Self::new(Launch::new("gh", None, Default::default()))
    }
}

impl GitHub {
    pub fn new(program: Launch) -> Self {
        Self {
            program,
            signed_in: Mutex::default(),
            memory: batch::Memory::default(),
            logs: checks::Logs::default(),
        }
    }

    async fn run(&self, place: &Place, args: &[&str]) -> Result<String, Failure> {
        self.call(place, args).run().await
    }

    fn call<'a>(&'a self, place: &'a Place, args: &[&str]) -> Call<'a> {
        let call = Call::new(&self.program, args).within(&place.folder);
        // Without this, some commands go to github.com, whatever the repository is.
        call.on(place.host.as_deref())
    }

    /// Fails if the user is not signed in on the host. `again` asks also if that was seen a moment ago.
    pub async fn sign_in(&self, place: &Place, again: bool) -> Result<(), Failure> {
        let host = place.host.as_deref().unwrap_or("github.com");
        let seen = || {
            // Every change is a single step, so the map is whole after a panic.
            let seen = self.signed_in.lock();
            seen.unwrap_or_else(PoisonError::into_inner)
        };
        let is_fresh = |at: &Instant| at.elapsed() < FRESH;
        if !again && seen().get(host).is_some_and(is_fresh) {
            return Ok(());
        }
        match self.run(place, &user(host)).await {
            Ok(_) => {
                seen().insert(host.to_owned(), Instant::now());
                Ok(())
            }
            Err(failure) => {
                seen().remove(host);
                Err(failure)
            }
        }
    }

    /// Whether a host has a GitHub on which the user is signed in.
    pub async fn is_on(&self, host: &str) -> Result<bool, Failure> {
        let ask = |args: &[&str]| Call::new(&self.program, args).quietly(SHORT).run();
        // Without a sign-in, `gh` would ask any host, and one that answers everything would look like GitHub.
        match ask(&["auth", "token", "--hostname", host]).await {
            Ok(_) => {}
            Err(Failure::Refused { said, .. }) => {
                let said = said.to_lowercase();
                if said.contains("no oauth token") {
                    return Ok(false);
                }
                // An old `gh` cannot say it. Then only the question below can tell.
                let is_old = said.contains("unknown command") || said.contains("unknown flag");
                if !is_old {
                    return Err(HostUnclear(host.to_owned()));
                }
            }
            Err(Failure::NotInstalled) => return Err(Failure::NotInstalled),
            Err(_) => return Err(HostUnclear(host.to_owned())),
        }
        match ask(&user(host)).await {
            Ok(_) => Ok(true),
            Err(Failure::SignedOut { .. }) => Ok(false),
            Err(Failure::NotInstalled) => Err(Failure::NotInstalled),
            Err(_) => Err(HostUnclear(host.to_owned())),
        }
    }
}

impl GitHub {
    /// The repository that this one was copied from, where its issues and pull requests are.
    pub async fn parent(&self, place: &Place) -> Result<Option<Repository>, Failure> {
        let Some(origin) = self.origin(place).await else {
            return Ok(None);
        };
        let view = self.view_of(place, &origin).await?;
        Ok(view.parent())
    }
}

/// Uses the sign-in, as the commands do that come after it.
fn user(host: &str) -> [&str; 5] {
    ["api", "--hostname", host, "--silent", "user"]
}

#[cfg(test)]
mod tests;
