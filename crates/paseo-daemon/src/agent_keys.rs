//! The secrets with which running agents reach the daemon's tools. They are only in memory, and
//! each is good for as long as the conversation that got it is open.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// Who has a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub agent: String,
    pub provider: String,
}

/// All secrets that are good now. Only their digests are kept, so that looking for one takes the
/// same time whether a guess is close or not.
#[derive(Default)]
pub struct AgentKeys(Mutex<HashMap<[u8; 32], Holder>>);

impl AgentKeys {
    pub fn make(self: &Arc<Self>, holder: Holder) -> AgentKey {
        let secret = BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        self.all().insert(digest(&secret), holder);
        AgentKey {
            secret,
            keys: Arc::clone(self),
        }
    }

    pub fn holder(&self, secret: &str) -> Option<Holder> {
        self.all().get(&digest(secret)).cloned()
    }

    fn all(&self) -> MutexGuard<'_, HashMap<[u8; 32], Holder>> {
        // It is changed in one step, so it is whole after a panic.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn digest(secret: &str) -> [u8; 32] {
    Sha256::digest(secret).into()
}

/// A secret that is good until this is dropped.
pub struct AgentKey {
    secret: String,
    keys: Arc<AgentKeys>,
}

impl AgentKey {
    pub fn secret(&self) -> &str {
        &self.secret
    }
}

impl Drop for AgentKey {
    fn drop(&mut self) {
        self.keys.all().remove(&digest(&self.secret));
    }
}

/// Leaves the secret out, so that it never reaches a log.
impl fmt::Debug for AgentKey {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str("AgentKey")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_good_until_its_conversation_ends() {
        let keys = Arc::new(AgentKeys::default());
        let holder = |agent: &str| Holder {
            agent: agent.into(),
            provider: "mock".into(),
        };
        let (a, b) = (keys.make(holder("a")), keys.make(holder("a")));
        assert_eq!(a.secret().len(), 43);
        assert_ne!(a.secret(), b.secret());
        assert_eq!(keys.holder(a.secret()), Some(holder("a")));
        assert_eq!(keys.holder(""), None);
        assert_eq!(keys.holder(&a.secret()[1..]), None);
        assert!(!format!("{a:?}").contains(a.secret()));

        let old = a.secret().to_owned();
        drop(a);
        assert_eq!(keys.holder(&old), None);
        assert_eq!(keys.holder(b.secret()), Some(holder("a")));
    }
}
