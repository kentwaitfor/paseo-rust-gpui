//! Which OpenCode the daemon works with: one that the user named, one that already runs on this
//! machine, or one of its own.

use std::collections::BTreeMap;
use std::net::{IpAddr, UdpSocket};
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use url::{Host, Url};

use super::http::Api;
use crate::providers::ProviderError;

const ADDRESS: &str = "PASEO_OPENCODE_SERVER_URL";
const PASSWORD: &str = "PASEO_OPENCODE_SERVER_PASSWORD";
pub const BRIDGE_ADDRESS: &str = "PASEO_OPENCODE_BRIDGE_URL";
pub const BRIDGE_PORT: &str = "PASEO_OPENCODE_BRIDGE_PORT";

/// Settings that are about reaching a server, not about how it runs.
const REACHING: [&str; 4] = [ADDRESS, PASSWORD, BRIDGE_ADDRESS, BRIDGE_PORT];
/// Settings that are about finding a running server.
const FINDING: [&str; 3] = ["XDG_CONFIG_HOME", "XDG_STATE_HOME", "OPENCODE_CONFIG_DIR"];
const PROBE_LIMIT: Duration = Duration::from_secs(2);

/// The environment of the provider: the user's settings for it, and what the daemon inherited.
#[derive(Clone)]
pub struct Surroundings {
    pub settings: BTreeMap<String, String>,
    pub inherited: fn(&str) -> Option<String>,
}

impl Surroundings {
    pub fn get(&self, name: &str) -> Option<String> {
        let own = self.settings.get(name).cloned();
        own.or_else(|| (self.inherited)(name))
    }

    /// The port that the user chose for the plugin.
    pub fn bridge_port(&self) -> Result<Option<u16>, ProviderError> {
        let port = self.settings.get(BRIDGE_PORT);
        let Some(port) = port.filter(|port| !port.is_empty()) else {
            return Ok(None);
        };
        let number = port.parse().ok().filter(|port| *port != 0);
        let wrong = format!("{BRIDGE_PORT} must be an integer between 1 and 65535");
        number.map(Some).ok_or(ProviderError(wrong))
    }

    /// The address of the daemon's side of the plugin, as OpenCode sees it.
    pub fn bridge_address(&self) -> Result<Option<String>, ProviderError> {
        let Some(address) = self.get(BRIDGE_ADDRESS).filter(|own| !own.is_empty()) else {
            return Ok(None);
        };
        let is_web = |url: Url| matches!(url.scheme(), "http" | "https");
        match Url::parse(&address).is_ok_and(is_web) {
            true => Ok(Some(address)),
            false => Err(ProviderError(format!(
                "{BRIDGE_ADDRESS} must be an absolute HTTP or HTTPS URL"
            ))),
        }
    }
}

/// A server that somebody else started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub url: Url,
    pub password: Option<String>,
}

impl Place {
    pub fn api(&self) -> Result<Api, ProviderError> {
        let mut api = Api::at(&self.url)?;
        if let Some(password) = &self.password {
            api.sign_in(password);
        }
        Ok(api)
    }

    /// The address as people write it.
    pub fn shown(&self) -> &str {
        self.url.as_str().trim_end_matches('/')
    }

    pub fn is_local(&self) -> bool {
        let is_own = |address: IpAddr| {
            address.is_loopback()
                || address.is_unspecified()
                // Only the machine's own addresses can be used.
                || UdpSocket::bind((address, 0)).is_ok()
        };
        match self.url.host() {
            Some(Host::Domain(name)) => name == "localhost",
            Some(Host::Ipv4(address)) => is_own(address.into()),
            Some(Host::Ipv6(address)) => is_own(address.into()),
            None => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// The daemon starts one.
    Own,
    /// The user named it.
    Named(Place),
    /// It runs on this machine for all programs of the user.
    Found(Place),
}

pub async fn choose(around: &Surroundings) -> Result<Choice, ProviderError> {
    if let Some(place) = named(around)? {
        let others: Vec<_> = others(around, &[]).collect();
        if !others.is_empty() {
            return Err(ProviderError(format!(
                "OpenCode provider environment configures the server process and cannot be used \
                 with an existing OpenCode server: {}.",
                others.join(", ")
            )));
        }
        return Ok(Choice::Named(place));
    }
    // A running server does not know these.
    if others(around, &FINDING).next().is_some() {
        return Ok(Choice::Own);
    }
    let found = find(around).await.filter(Place::is_local);
    Ok(found.map_or(Choice::Own, Choice::Found))
}

/// The user's settings that only work for a server that the daemon starts.
fn others<'a>(around: &'a Surroundings, known: &'a [&str]) -> impl Iterator<Item = &'a str> {
    let names = around.settings.keys().map(String::as_str);
    names.filter(|name| !REACHING.contains(name) && !known.contains(name))
}

fn named(around: &Surroundings) -> Result<Option<Place>, ProviderError> {
    let given = around.get(ADDRESS).unwrap_or_default();
    let given = given.trim();
    if given.is_empty() {
        return Ok(None);
    }
    let wrong = |what: &str| ProviderError(format!("{ADDRESS} must {what}, received \"{given}\""));
    let url = Url::parse(given).map_err(|_| wrong("be an absolute URL"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(wrong("use http or https"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ProviderError(format!(
            "{ADDRESS} must not contain credentials; use {PASSWORD}"
        )));
    }
    let password = around.get(PASSWORD).filter(|password| !password.is_empty());
    Ok(Some(Place { url, password }))
}

/// What a running OpenCode writes down for other programs.
#[derive(Deserialize)]
struct Note {
    url: String,
    password: Option<String>,
    pid: u64,
    version: Option<String>,
}

#[derive(Deserialize)]
struct Info {
    version: String,
    pid: u64,
}

/// The running server, if it is the one that wrote the note and if we can talk to it.
async fn find(around: &Surroundings) -> Option<Place> {
    let states = around.get("XDG_STATE_HOME").map(PathBuf::from);
    let usual = || Some(PathBuf::from(around.get("HOME")?).join(".local/state"));
    let note = states.or_else(usual)?.join("opencode/service.json");
    let note = tokio::fs::read(note).await.ok()?;
    let note: Note = serde_json::from_slice(&note).ok()?;
    let place = Place {
        url: Url::parse(&note.url).ok()?,
        password: note.password,
    };
    let api = place.api().ok()?;
    let info = tokio::time::timeout(PROBE_LIMIT, api.get::<Info>("/api/info", &[])).await;
    let info = info.ok()?.ok()?;
    let is_same = info.pid == note.pid && note.version.is_none_or(|noted| noted == info.version);
    (is_same && is_compatible(&info.version)).then_some(place)
}

/// Whether this module can talk to a server with this version.
pub fn is_compatible(version: &str) -> bool {
    let number = version.split(['-', '+']).next().unwrap_or_default();
    let parts: Vec<_> = number.split('.').collect();
    let [major, minor, patch] = parts[..] else {
        return false;
    };
    let digits = |text: &str| {
        let is_number = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        text.parse::<u64>().ok().filter(|_| is_number)
    };
    let (Some(minor), Some(patch)) = (digits(minor), digits(patch)) else {
        return false;
    };
    major == "2" && (minor, patch) >= (0, 10)
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::http::HeaderMap;
    use axum::routing::get;
    use serde_json::{Value, json};

    use super::*;
    use crate::adapters::files::TestFolder;

    fn around(settings: &[(&str, &str)]) -> Surroundings {
        let settings = settings.iter();
        Surroundings {
            settings: settings
                .map(|(name, value)| ((*name).into(), (*value).into()))
                .collect(),
            inherited: |_| None,
        }
    }

    async fn refused(settings: &[(&str, &str)]) -> String {
        choose(&around(settings)).await.unwrap_err().0
    }

    #[tokio::test]
    async fn a_named_server_is_taken_as_it_is() {
        let address = (ADDRESS, " http://box:4096/ ");
        let Choice::Named(place) = choose(&around(&[address, (PASSWORD, "x")])).await.unwrap()
        else {
            panic!("it was not taken");
        };
        assert_eq!(place.shown(), "http://box:4096");
        assert_eq!(place.password.as_deref(), Some("x"));
        assert!(!place.is_local());
        let error = refused(&[address, ("KEY", "1"), ("OTHER", "2")]).await;
        assert!(error.ends_with("OpenCode server: KEY, OTHER."), "{error}");
        let error = refused(&[(ADDRESS, "box")]).await;
        assert!(error.ends_with("must be an absolute URL, received \"box\""));
        let error = refused(&[(ADDRESS, "ftp://box")]).await;
        assert!(error.contains("must use http or https"));
        let error = refused(&[(ADDRESS, "http://me:secret@box")]).await;
        assert!(!error.contains("secret"));
    }

    /// A service on this machine, and the folder with its note.
    async fn service(note: impl Fn(u16) -> Value) -> TestFolder {
        let answer = |headers: HeaderMap| async move {
            // opencode:word
            assert_eq!(headers["authorization"], "Basic b3BlbmNvZGU6d29yZA==");
            axum::Json(json!({ "version": "2.6.7", "pid": 7 }))
        };
        let router = Router::new().route("/api/info", get(answer));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let folder = TestFolder::new();
        let place = folder.0.join("opencode");
        std::fs::create_dir(&place).unwrap();
        std::fs::write(place.join("service.json"), note(port).to_string()).unwrap();
        folder
    }

    #[tokio::test]
    async fn a_running_server_is_found_if_its_note_is_true() {
        let note = |port: u16| {
            json!({ "url": format!("http://127.0.0.1:{port}"), "password": "word", "pid": 7,
                    "version": "2.6.7" })
        };
        let with = |name: &'static str, value: Value| {
            move |port| {
                let mut note = note(port);
                note[name] = value.clone();
                note
            }
        };
        let folder = service(note).await;
        let states = ("XDG_STATE_HOME", folder.0.to_str().unwrap());
        assert!(matches!(
            choose(&around(&[states])).await.unwrap(),
            Choice::Found(_)
        ));
        // It would not know this variable.
        let own = choose(&around(&[states, ("KEY", "1")])).await.unwrap();
        assert_eq!(own, Choice::Own);

        for (name, value) in [
            ("pid", json!(8)),
            ("version", json!("2.6.6")),
            ("url", json!("http://127.0.0.1:1")),
        ] {
            let folder = service(with(name, value)).await;
            let states = ("XDG_STATE_HOME", folder.0.to_str().unwrap());
            assert_eq!(choose(&around(&[states])).await.unwrap(), Choice::Own);
        }
        assert_eq!(choose(&around(&[])).await.unwrap(), Choice::Own);
    }

    #[test]
    fn only_new_versions_of_opencode_2_fit() {
        for version in ["2.0.10", "2.1.0", "2.6.7-beta.1", "2.0.29+x"] {
            assert!(is_compatible(version), "{version}");
        }
        for version in ["2.0.9", "1.14.46", "3.0.0", "2.1", "2.+1.0", "2.1.0.1", ""] {
            assert!(!is_compatible(version), "{version}");
        }
    }

    #[test]
    fn this_machine_is_known_by_its_addresses() {
        let is_local = |url: &str| {
            let url = Url::parse(url).unwrap();
            let password = None;
            Place { url, password }.is_local()
        };
        for own in ["http://localhost:1", "http://[::1]:1", "http://0.0.0.0:1"] {
            assert!(is_local(own), "{own}");
        }
        // An address that is only for examples.
        assert!(!is_local("http://192.0.2.1:1"));
        assert!(!is_local("http://example.com"));
    }
}
