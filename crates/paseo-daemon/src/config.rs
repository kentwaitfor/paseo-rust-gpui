//! Settings from the environment and `config.json`.

mod providers;

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use indexmap::IndexMap;
use serde_json::{Value, json};

pub use self::providers::{ModelSettings, ProviderSettings};
use crate::adapters::files;

const DEFAULT_LISTEN: &str = "127.0.0.1:6869";
/// Where an installed Paseo listens. Two daemons never share an address or a data folder.
const PASEO_PORT: &str = "6767";

/// The folders that everything else is found from.
#[derive(Debug)]
pub struct Places {
    /// The user's own folder, for paths that start with `~`.
    pub user_home: PathBuf,
    /// The data folder.
    pub home: PathBuf,
}

impl Places {
    /// `variable` reads one environment variable.
    pub fn find(variable: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let user_home = PathBuf::from(variable("HOME").context("HOME is not set")?);
        let home = match variable("PASEO_HOME") {
            Some(path) => match path.strip_prefix("~/") {
                Some(rest) => user_home.join(rest),
                None => std::path::absolute(path)?,
            },
            None => user_home.join(".paseo-rust"),
        };
        Ok(Self { user_home, home })
    }
}

#[derive(Debug)]
pub struct Config {
    /// The user's own folder, for paths that start with `~`.
    pub user_home: PathBuf,
    pub home: PathBuf,
    pub listen: String,
    pub server_id: Option<String>,
    pub password: Password,
    /// Offers the test provider.
    pub development: bool,
    /// Paseo's desktop app started this daemon.
    pub desktop: bool,
    /// What the user changed about the providers, and providers of their own.
    pub providers: IndexMap<String, ProviderSettings>,
}

/// The password that clients need, and where it was set.
#[derive(Debug, PartialEq)]
pub enum Password {
    None,
    /// Plain text, from `PASEO_PASSWORD`.
    Environment(String),
    /// A bcrypt hash, from `config.json`.
    Saved(String),
}

impl Config {
    /// `variable` reads one environment variable.
    pub fn load(variable: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let Places { user_home, home } = Places::find(&variable)?;
        files::private_folder(&home)?;
        let saved = saved_settings(&home)?;

        let listen = variable("PASEO_LISTEN")
            .or_else(|| text_at(&saved, "/daemon/listen"))
            .unwrap_or_else(|| DEFAULT_LISTEN.into());
        if listen.rsplit(':').next() == Some(PASEO_PORT) {
            bail!("port {PASEO_PORT} belongs to an installed Paseo");
        }
        let password = match variable("PASEO_PASSWORD") {
            Some(text) if text.is_empty() => saved_password(&saved),
            Some(text) if text.trim().is_empty() => bail!(
                "PASEO_PASSWORD contains only whitespace. Set a password, or unset PASEO_PASSWORD to run without one."
            ),
            Some(text) => Password::Environment(text.trim().into()),
            None => saved_password(&saved),
        };
        let providers = providers::read(saved.pointer("/agents/providers"))
            .context("config.json: agents.providers")?;
        Ok(Self {
            providers,
            user_home,
            home,
            listen,
            server_id: variable("PASEO_SERVER_ID"),
            password,
            desktop: variable("PASEO_DESKTOP_MANAGED").as_deref() == Some("1"),
            development: variable("PASEO_NODE_ENV").as_deref() == Some("development"),
        })
    }
}

fn text_at(saved: &Value, pointer: &str) -> Option<String> {
    saved.pointer(pointer)?.as_str().map(str::to_owned)
}

fn saved_password(saved: &Value) -> Password {
    text_at(saved, "/daemon/auth/password").map_or(Password::None, Password::Saved)
}

/// Reads `config.json`, and writes one with the defaults if there is none.
fn saved_settings(home: &Path) -> anyhow::Result<Value> {
    let path = home.join("config.json");
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .with_context(|| format!("{} is not valid JSON", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let settings = json!({ "version": 1, "daemon": { "listen": DEFAULT_LISTEN } });
            files::write_private(&path, &format!("{settings:#}\n"))?;
            Ok(settings)
        }
        Err(error) => Err(error).with_context(|| format!("cannot read {}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(settings: &[(&str, &str)], saved: Option<&str>) -> anyhow::Result<Config> {
        let home = std::env::temp_dir().join(format!("paseo-config-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&home)?;
        if let Some(saved) = saved {
            std::fs::write(home.join("config.json"), saved)?;
        }
        let config = Config::load(|name| match name {
            "HOME" => Some("/nowhere".into()),
            "PASEO_HOME" => Some(home.to_str()?.into()),
            _ => settings
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).into()),
        });
        std::fs::remove_dir_all(&home)?;
        config
    }

    #[test]
    fn the_environment_wins_over_the_saved_settings() {
        let saved = r#"{"daemon":{"listen":"127.0.0.1:7000","auth":{"password":"hash"}}}"#;
        let config = load(&[], Some(saved)).unwrap();
        assert_eq!(config.listen, "127.0.0.1:7000");
        assert_eq!(config.password, Password::Saved("hash".into()));
        let settings = [
            ("PASEO_LISTEN", "127.0.0.1:7001"),
            ("PASEO_PASSWORD", "secret"),
        ];
        let config = load(&settings, Some(saved)).unwrap();
        assert_eq!(config.listen, "127.0.0.1:7001");
        assert_eq!(config.password, Password::Environment("secret".into()));
    }

    #[test]
    fn a_blank_password_and_the_port_of_an_installed_paseo_are_refused() {
        assert_eq!(load(&[], None).unwrap().listen, DEFAULT_LISTEN);
        assert!(load(&[("PASEO_PASSWORD", "  ")], None).is_err());
        assert!(load(&[("PASEO_LISTEN", "127.0.0.1:6767")], None).is_err());
        assert!(load(&[], Some("not json")).is_err());
    }
}
