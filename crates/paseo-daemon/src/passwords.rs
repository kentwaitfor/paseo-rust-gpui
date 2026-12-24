//! Checks passwords, a few at a time and slower after wrong ones.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use paseo_core::access::{AttemptPace, Refusal};
use tokio::sync::{Semaphore, watch};

use crate::config::{Password, Settings, SettingsError};

const COST: u32 = 12;
/// The method that hashes a password ignores everything after these.
const LONGEST_IN_BYTES: usize = 72;
const AT_ONCE: usize = 2;
const WAITING: usize = 16;

/// Everybody who came in without the new password has to go.
#[derive(Debug, Clone)]
pub struct Cut {
    /// There was another password before.
    pub had_one: bool,
    /// The session of the client that set the password, which stays.
    pub except: String,
}

/// Why the password stays as it is.
#[derive(Debug, thiserror::Error)]
pub enum NotChanged {
    #[error("Daemon password is controlled by PASEO_PASSWORD")]
    Environment,
    #[error("Password cannot be empty")]
    Empty,
    #[error("Password must be {LONGEST_IN_BYTES} bytes or fewer")]
    TooLong,
    #[error("Current password is required")]
    CurrentMissing,
    #[error("Current password is incorrect")]
    CurrentWrong,
    #[error("The password could not be hashed")]
    Hash,
    #[error(transparent)]
    NotSaved(#[from] SettingsError),
}

impl NotChanged {
    /// The name that programs know it by.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Environment => "managed_by_env",
            Self::Empty | Self::TooLong => "invalid_password",
            Self::CurrentMissing => "current_password_required",
            Self::CurrentWrong => "incorrect_password",
            Self::Hash | Self::NotSaved(_) => "handler_error",
        }
    }
}

pub struct Passwords {
    hash: Mutex<Option<String>>,
    cuts: watch::Sender<Option<Cut>>,
    /// Held during a change, so that each one starts from the one before.
    changing: tokio::sync::Mutex<()>,
    from_environment: bool,
    checks: Semaphore,
    /// Checks running or waiting.
    pending: AtomicUsize,
    pace: Mutex<AttemptPace>,
}

impl Passwords {
    pub fn new(password: Password) -> anyhow::Result<Self> {
        let from_environment = matches!(password, Password::Environment(_));
        let hash = match password {
            Password::None => None,
            Password::Environment(text) => Some(bcrypt::hash(text, COST)?),
            Password::Saved(hash) => Some(hash),
        };
        Ok(Self {
            hash: Mutex::new(hash),
            cuts: watch::Sender::default(),
            changing: tokio::sync::Mutex::default(),
            from_environment,
            checks: Semaphore::new(AT_ONCE),
            pending: AtomicUsize::new(0),
            pace: Mutex::default(),
        })
    }

    pub fn is_set(&self) -> bool {
        self.hash().is_some()
    }

    pub fn set_by_environment(&self) -> bool {
        self.from_environment
    }

    pub async fn check(&self, password: String) -> Result<(), Refusal> {
        let Some(hash) = self.hash() else {
            return Ok(());
        };
        let _place = Place::take(&self.pending).ok_or(Refusal::Throttled)?;
        // The semaphore is never closed. If it were, refusing is the safe answer.
        let _slot = self
            .checks
            .acquire()
            .await
            .map_err(|_| Refusal::Throttled)?;
        let wait = self.pace().reserve(Instant::now());
        tokio::time::sleep(wait).await;
        let checked = hash.clone();
        let right = tokio::task::spawn_blocking(move || bcrypt::verify(password, &checked)).await;
        // A saved hash that cannot be read, or a check that crashed, counts as a wrong password.
        if matches!(right, Ok(Ok(true))) {
            self.pace().succeeded();
            // The password may have changed meanwhile, and then the old one is wrong.
            let now = self.hash();
            if now.is_some_and(|now| now != hash) {
                return Err(Refusal::IncorrectPassword);
            }
            Ok(())
        } else {
            self.pace().failed(Instant::now());
            Err(Refusal::IncorrectPassword)
        }
    }

    /// Tells from now on when connections have to end.
    pub fn cuts(&self) -> watch::Receiver<Option<Cut>> {
        self.cuts.subscribe()
    }

    /// Sets another password, or none, and saves that. Whoever did not come through the user's own
    /// socket has to know the `current` one. `false` if there was none and there is none. All
    /// connections but those of the `session` that asked have to end then.
    pub async fn change(
        &self,
        password: Option<String>,
        current: Option<String>,
        (session, is_local): (&str, bool),
        settings: &Settings,
    ) -> Result<bool, NotChanged> {
        let _one = self.changing.lock().await;
        if self.from_environment {
            return Err(NotChanged::Environment);
        }
        match password.as_ref().map(String::len) {
            Some(0) => return Err(NotChanged::Empty),
            Some(length) if length > LONGEST_IN_BYTES => return Err(NotChanged::TooLong),
            _ => {}
        }
        if self.is_set() && !is_local {
            let current = current.filter(|current| !current.is_empty());
            let current = current.ok_or(NotChanged::CurrentMissing)?;
            let checked = self.check(current).await;
            checked.map_err(|_| NotChanged::CurrentWrong)?;
        }
        if password.is_none() && !self.is_set() {
            return Ok(false);
        }
        let hash = match password {
            Some(password) => {
                let hash = tokio::task::spawn_blocking(move || bcrypt::hash(password, COST)).await;
                let hash = hash.ok().and_then(Result::ok);
                Some(hash.ok_or(NotChanged::Hash)?)
            }
            None => None,
        };
        settings.save_password(hash.clone()).await?;
        let is_set = hash.is_some();
        let before = std::mem::replace(&mut *self.lock_hash(), hash);
        if is_set {
            let had_one = before.is_some();
            let except = session.into();
            self.cuts.send_replace(Some(Cut { had_one, except }));
        }
        self.pace().succeeded();
        Ok(true)
    }

    fn hash(&self) -> Option<String> {
        self.lock_hash().clone()
    }

    fn lock_hash(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        // The hash is replaced in one step, so it is whole after a panic.
        self.hash
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn pace(&self) -> std::sync::MutexGuard<'_, AttemptPace> {
        // The pace stays usable even if a thread stopped while holding it.
        self.pace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A place among the checks, given back when dropped, also when the client leaves early.
struct Place<'a>(&'a AtomicUsize);

impl<'a> Place<'a> {
    fn take(pending: &'a AtomicUsize) -> Option<Self> {
        let place = Self(pending);
        (pending.fetch_add(1, Ordering::Relaxed) < AT_ONCE + WAITING).then_some(place)
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use serde_json::Value;

    #[tokio::test]
    async fn only_the_right_password_passes() {
        let passwords = Passwords::new(Password::Saved(bcrypt::hash("right", 4).unwrap())).unwrap();
        assert_eq!(passwords.check("right".into()).await, Ok(()));
        assert_eq!(
            passwords.check("wrong".into()).await,
            Err(Refusal::IncorrectPassword)
        );
        let broken = Passwords::new(Password::Saved("not a hash".into())).unwrap();
        assert_eq!(
            broken.check("right".into()).await,
            Err(Refusal::IncorrectPassword)
        );
        assert_eq!(
            Passwords::new(Password::None)
                .unwrap()
                .check("any".into())
                .await,
            Ok(())
        );
    }

    #[tokio::test]
    async fn a_changed_password_counts_at_once_and_is_saved() {
        let folder = TestFolder::new();
        let file = folder.0.join("config.json");
        let settings = Settings::new(file.clone(), &Value::Null, String::new(), vec![]);
        let saved = || -> Value {
            let text = std::fs::read(&file).unwrap_or_default();
            serde_json::from_slice(&text).unwrap_or_default()
        };
        let passwords = Passwords::new(Password::None).unwrap();
        let change = async |new: Option<&str>, current: Option<&str>, is_local| {
            let (new, current) = (new.map(str::to_owned), current.map(str::to_owned));
            let changed = passwords
                .change(new, current, ("s", is_local), &settings)
                .await;
            changed.map_err(|error| error.to_string())
        };
        assert_eq!(change(None, None, false).await, Ok(false));
        assert_eq!(change(Some("first"), None, false).await, Ok(true));
        let hash = saved()["daemon"]["auth"]["password"].clone();
        assert!(hash.as_str().unwrap().starts_with("$2"), "{hash}");
        assert_eq!(passwords.check("first".into()).await, Ok(()));

        let long = "x".repeat(73);
        for (new, current, why) in [
            (Some("second"), None, "Current password is required"),
            (None, Some("wrong"), "Current password is incorrect"),
            (Some(""), Some("first"), "Password cannot be empty"),
            (
                Some(&*long),
                Some("first"),
                "Password must be 72 bytes or fewer",
            ),
        ] {
            assert_eq!(change(new, current, false).await, Err(why.into()));
        }
        assert_eq!(saved()["daemon"]["auth"]["password"], hash);

        assert_eq!(change(Some("second"), Some("first"), false).await, Ok(true));
        assert!(passwords.check("first".into()).await.is_err());
        assert_eq!(change(None, None, true).await, Ok(true));
        assert!(!passwords.is_set());
        assert_eq!(saved()["daemon"].get("auth"), None);
    }

    #[tokio::test]
    async fn the_password_of_the_environment_stays() {
        let settings = Settings::default();
        let passwords = Passwords::new(Password::Environment("p".into())).unwrap();
        let changed = passwords.change(None, None, ("s", true), &settings).await;
        assert!(matches!(changed, Err(NotChanged::Environment)));
    }

    #[test]
    fn places_run_out_and_come_back() {
        let pending = AtomicUsize::new(0);
        let places: Vec<_> = (0..18).map_while(|_| Place::take(&pending)).collect();
        assert_eq!(places.len(), 18);
        assert!(Place::take(&pending).is_none());
        drop(places);
        assert_eq!(pending.load(Ordering::Relaxed), 0);
    }
}
