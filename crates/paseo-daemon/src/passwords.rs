//! Checks passwords, a few at a time and slower after wrong ones.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use paseo_core::access::{AttemptPace, Refusal};
use tokio::sync::Semaphore;

use crate::config::Password;

const COST: u32 = 12;
const AT_ONCE: usize = 2;
const WAITING: usize = 16;

pub struct Passwords {
    hash: Option<String>,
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
            hash,
            from_environment,
            checks: Semaphore::new(AT_ONCE),
            pending: AtomicUsize::new(0),
            pace: Mutex::default(),
        })
    }

    pub fn is_set(&self) -> bool {
        self.hash.is_some()
    }

    pub fn set_by_environment(&self) -> bool {
        self.from_environment
    }

    pub async fn check(&self, password: String) -> Result<(), Refusal> {
        let Some(hash) = self.hash.clone() else {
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
        let right = tokio::task::spawn_blocking(move || bcrypt::verify(password, &hash)).await;
        // A saved hash that cannot be read, or a check that crashed, counts as a wrong password.
        if matches!(right, Ok(Ok(true))) {
            self.pace().succeeded();
            Ok(())
        } else {
            self.pace().failed(Instant::now());
            Err(Refusal::IncorrectPassword)
        }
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
