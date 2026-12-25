//! What tells this daemon from others: its lasting id in `server-id`, and its keys for connections
//! through a relay in `daemon-keypair.json`.

use std::fmt;
use std::io;
use std::path::Path;

use anyhow::ensure;
use base64::Engine;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD};
use crypto_box::SecretKey;
use paseo_relay::DaemonKeys;
use serde::{Deserialize, Serialize};

use super::files;

/// `chosen` comes from `PASEO_SERVER_ID`. It wins, and is saved only if no id was saved before.
pub fn server_id(home: &Path, chosen: Option<&str>) -> io::Result<String> {
    let path = home.join("server-id");
    let saved = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text.trim().to_owned()).filter(|id| !id.is_empty()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let chosen = chosen.map(str::trim).filter(|id| !id.is_empty());
    let id = match (chosen, &saved) {
        (Some(chosen), _) => chosen.to_owned(),
        (None, Some(saved)) => saved.clone(),
        (None, None) => format!(
            "srv_{}",
            BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 9]>())
        ),
    };
    if saved.is_none() {
        files::write_private(&path, format!("{id}\n"))?;
    }
    Ok(id)
}

/// The half of the daemon's keys that clients may know, in base64.
#[derive(Clone)]
pub struct PublicKey(pub String);

/// Without the key, because whoever knows it can pair, as with a link.
impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublicKey").finish_non_exhaustive()
    }
}

pub struct KeyPair {
    pub public: PublicKey,
    /// For connections that come through the relay.
    pub keys: DaemonKeys,
}

/// Makes the keys if there are none. Like Paseo, it also replaces keys that cannot be read, and
/// then clients have to pair again.
pub fn key_pair(home: &Path) -> anyhow::Result<KeyPair> {
    let path = home.join("daemon-keypair.json");
    if let Some(text) = files::read_optional(&path)? {
        match check_keys(&text) {
            Ok(pair) => {
                files::private_file(&path)?;
                return Ok(pair);
            }
            Err(error) => tracing::warn!(%error, "the daemon's keys are broken and are replaced"),
        }
    }
    let secret = SecretKey::from(rand::random::<[u8; 32]>());
    let keys = SavedKeys {
        v: 2,
        public_key_b64: BASE64_STANDARD.encode(secret.public_key().as_bytes()),
        secret_key_b64: BASE64_STANDARD.encode(secret.to_bytes()),
    };
    let text = format!("{}\n", serde_json::to_string_pretty(&keys)?);
    files::write_private(&path, &text)?;
    keys.pair()
}

fn check_keys(text: &str) -> anyhow::Result<KeyPair> {
    let saved: SavedKeys = serde_json::from_str(text)?;
    for key in [&saved.public_key_b64, &saved.secret_key_b64] {
        ensure!(
            BASE64_STANDARD.decode(key)?.len() == 32,
            "a key has the wrong length"
        );
    }
    ensure!(saved.v == 2, "the version is unknown");
    saved.pair()
}

#[derive(Serialize, Deserialize)]
struct SavedKeys {
    v: u8,
    #[serde(rename = "publicKeyB64")]
    public_key_b64: String,
    #[serde(rename = "secretKeyB64")]
    secret_key_b64: String,
}

impl SavedKeys {
    fn pair(self) -> anyhow::Result<KeyPair> {
        Ok(KeyPair {
            keys: DaemonKeys::read(&self.secret_key_b64)?,
            public: PublicKey(self.public_key_b64),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_lasts_and_a_chosen_one_does_not_replace_it() {
        let home = std::env::temp_dir().join(format!("paseo-id-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&home).unwrap();
        let first = server_id(&home, None).unwrap();
        assert!(first.starts_with("srv_") && first.len() == 16, "{first}");
        assert_eq!(server_id(&home, Some("srv_test")).unwrap(), "srv_test");
        assert_eq!(server_id(&home, None).unwrap(), first);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn keys_stay_the_same_and_only_broken_ones_are_replaced() {
        let folder = files::TestFolder::new();
        let path = folder.0.join("daemon-keypair.json");
        let KeyPair { public, keys } = key_pair(&folder.0).unwrap();
        assert_eq!(keys.public().write(), public.0);
        assert_eq!(format!("{public:?}"), "PublicKey { .. }");
        let first = std::fs::read_to_string(&path).unwrap();
        key_pair(&folder.0).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), first);
        std::fs::write(&path, "{}").unwrap();
        key_pair(&folder.0).unwrap();
        check_keys(&std::fs::read_to_string(&path).unwrap()).unwrap();
    }
}
