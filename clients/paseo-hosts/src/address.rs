//! The address of a daemon: as somebody typed it, and as a `tcp://` URI.

use std::fmt;

use url::{Url, form_urlencoded};

use crate::Password;
use crate::javascript::{decode_uri_component, is_space, trim};
use crate::offer::is_pairing_link;

/// Where a daemon listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    host: String,
    port: u16,
    is_ipv6: bool,
}

impl Endpoint {
    /// Reads `box:6767` or `[::1]:6767`.
    pub fn read(text: &str) -> Option<Self> {
        let (host, port) = trim(text).rsplit_once(':')?;
        let is_ipv6 = host.starts_with('[');
        let host = if is_ipv6 {
            let inner = host.strip_prefix('[')?.strip_suffix(']')?;
            (!inner.contains(']')).then_some(inner)?
        } else {
            host
        };
        let host = trim(host);
        let digits = (1..=5).contains(&port.len()) && port.bytes().all(|it| it.is_ascii_digit());
        let port = port.parse().ok().filter(|port| digits && *port > 0)?;
        (!host.is_empty()).then(|| Self {
            host: host.to_owned(),
            port,
            is_ipv6,
        })
    }

    /// Whether it leads to this machine itself.
    pub fn is_loopback(&self) -> bool {
        self.clone().with_loopback_named().host == "localhost"
    }

    pub(crate) fn host(&self) -> &str {
        &self.host
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    /// Every address of this machine itself becomes `localhost`.
    pub(crate) fn with_loopback_named(self) -> Self {
        let names: &[&str] = if self.is_ipv6 {
            &["127.0.0.1", "::1", "::"]
        } else {
            &["127.0.0.1", "0.0.0.0"]
        };
        if !names.contains(&self.host.as_str()) {
            return self;
        }
        Self {
            host: "localhost".into(),
            is_ipv6: false,
            ..self
        }
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { host, port, .. } = self;
        if self.is_ipv6 {
            write!(f, "[{host}]:{port}")
        } else {
            write!(f, "{host}:{port}")
        }
    }
}

/// Why a text can't be used, in Paseo's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotATcpUri {
    #[error("Host is required")]
    NoHostInForm,
    #[error("Port must be between 1 and 65535")]
    BadPortInForm,
    #[error("Invalid URL")]
    BadHostInForm,
    #[error("Connection URI is required")]
    Empty,
    #[error("Invalid connection URI")]
    NotAUri,
    #[error("Connection URI protocol must be tcp:")]
    OtherProtocol,
    #[error("Connection URI host is required")]
    NoHost,
    #[error("Connection URI port is required")]
    NoPort,
    #[error("Connection URI userinfo is not supported")]
    UserInfo,
    #[error("Invalid connection URI: port must be between 1 and 65535")]
    BadPort,
}

/// A `tcp://` URI that was read strictly.
pub(crate) struct TcpUri {
    pub endpoint: Endpoint,
    pub use_tls: bool,
    pub password: Option<Password>,
}

impl TcpUri {
    pub fn read(text: &str) -> Result<Self, NotATcpUri> {
        let text = trim(text);
        if text.is_empty() {
            return Err(NotATcpUri::Empty);
        }
        let url = Url::parse(text).map_err(|_| NotATcpUri::NotAUri)?;
        if url.scheme() != "tcp" {
            return Err(NotATcpUri::OtherProtocol);
        }
        let host = url.host_str().unwrap_or_default();
        if host.is_empty() {
            // The standard for URLs, which the original's reader follows here, refuses `tcp://@`.
            let (scheme, rest) = split_scheme(text);
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            return Err(if scheme.is_some() && authority.contains('@') {
                NotATcpUri::NotAUri
            } else {
                NotATcpUri::NoHost
            });
        }
        let port = url.port().ok_or(NotATcpUri::NoPort)?;
        if !url.username().is_empty() || url.password().is_some_and(|it| !it.is_empty()) {
            return Err(NotATcpUri::UserInfo);
        }
        if port == 0 {
            return Err(NotATcpUri::BadPort);
        }
        let inner = host.strip_prefix('[').and_then(|it| it.strip_suffix(']'));
        Ok(Self {
            endpoint: Endpoint {
                host: inner.unwrap_or(host).to_owned(),
                port,
                is_ipv6: inner.is_some(),
            },
            use_tls: first(&url, "ssl").as_deref() == Some("true"),
            password: first(&url, "password").and_then(Password::new),
        })
    }

    /// Without the password.
    pub fn to_text(&self) -> Result<String, NotATcpUri> {
        write(&self.endpoint, self.use_tls, None)
    }
}

/// The first value of this name in the query of a URL.
pub(crate) fn first(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

fn write(endpoint: &Endpoint, use_tls: bool, password: Option<&str>) -> Result<String, NotATcpUri> {
    let mut url =
        Url::parse(&format!("tcp://{endpoint}")).map_err(|_| NotATcpUri::BadHostInForm)?;
    if use_tls {
        url.query_pairs_mut().append_pair("ssl", "true");
    }
    if let Some(password) = password {
        url.query_pairs_mut().append_pair("password", password);
    }
    Ok(url.into())
}

/// The parts of an address, however it was typed. A bad port stays as it is, for whoever has to
/// say so.
#[derive(Default)]
pub(crate) struct Typed {
    /// In small letters, without `://`.
    pub scheme: Option<String>,
    pub host: String,
    /// Empty when nothing followed the colon.
    pub port: Option<String>,
    pub is_ipv6: bool,
    path: String,
    pub password: Option<String>,
    ssl: Option<bool>,
}

impl Typed {
    pub fn read(text: &str) -> Self {
        let text = trim(text);
        let (scheme, rest) = split_scheme(text);
        let before_hash = rest.split_once('#').map_or(rest, |(before, _)| before);
        let (before_query, query) = before_hash.split_once('?').unwrap_or((before_hash, ""));
        let query = query.strip_prefix('?').unwrap_or(query);
        let value = |name: &str| {
            form_urlencoded::parse(query.as_bytes())
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
        };
        let slash = before_query.find('/').unwrap_or(before_query.len());
        let (authority, path) = before_query.split_at(slash);
        let (authority, in_front) = if scheme.is_some() {
            split_password(authority)
        } else {
            (authority, None)
        };
        let (host, port, is_ipv6) = split_port(authority);
        Self {
            scheme,
            host: host.to_owned(),
            port: port.map(str::to_owned),
            is_ipv6,
            path: path.to_owned(),
            password: value("password").filter(|it| !it.is_empty()).or(in_front),
            ssl: match value("ssl").as_deref() {
                Some("true") => Some(true),
                Some("false") => Some(false),
                _ => None,
            },
        }
    }

    pub fn default_port(&self) -> Option<&'static str> {
        match self.scheme.as_deref()? {
            "https" | "wss" => Some("443"),
            "http" | "ws" => Some("80"),
            _ => None,
        }
    }

    /// What the text says about TLS, if it says anything.
    pub fn use_tls(&self) -> Option<bool> {
        match self.scheme.as_deref() {
            Some("https" | "wss") => Some(true),
            Some("http" | "ws") => Some(false),
            Some("tcp") => Some(self.ssl == Some(true)),
            _ => self.ssl,
        }
    }

    /// The port that was typed, if anything was.
    pub fn typed_port(&self) -> Option<&str> {
        self.port.as_deref().filter(|port| !port.is_empty())
    }

    pub fn host_in_uri(&self) -> String {
        if self.is_ipv6 {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        }
    }
}

fn split_scheme(text: &str) -> (Option<String>, &str) {
    let found = text.split_once("://").filter(|(scheme, _)| {
        scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|it| it.is_ascii_alphanumeric() || matches!(it, '+' | '.' | '-'))
    });
    match found {
        Some((scheme, rest)) => (Some(scheme.to_ascii_lowercase()), rest),
        None => (None, text),
    }
}

/// Splits `user:password@` off.
fn split_password(authority: &str) -> (&str, Option<String>) {
    let Some((user, host)) = authority.rsplit_once('@') else {
        return (authority, None);
    };
    let password = user
        .split_once(':')
        .map(|(_, password)| decode_uri_component(password).unwrap_or_else(|| password.to_owned()));
    (host, password.filter(|it| !it.is_empty()))
}

fn split_port(authority: &str) -> (&str, Option<&str>, bool) {
    if let Some((host, rest)) = authority
        .strip_prefix('[')
        .and_then(|it| it.split_once(']'))
    {
        let ends_line = |it: char| matches!(it, '\n' | '\r' | '\u{2028}' | '\u{2029}');
        match rest.strip_prefix(':') {
            Some(port) if !port.contains(ends_line) => return (host, Some(port), true),
            None if rest.is_empty() => return (host, None, true),
            _ => {}
        }
    }
    match authority.split_once(':') {
        Some((host, port)) if !port.contains(':') => (host, Some(port), false),
        found => (authority, None, found.is_some()),
    }
}

fn valid_port(text: &str) -> Option<u16> {
    if text.is_empty() || !text.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    let digits = text.trim_start_matches('0');
    digits.parse().ok().filter(|port| *port > 0)
}

/// What a pasted address says about each field of the form.
pub(crate) struct Pasted {
    pub host: String,
    pub port: Option<String>,
    pub use_tls: Option<bool>,
    pub password: Option<String>,
}

impl Pasted {
    /// Nothing for a plain host, a link for pairing, and what is no address.
    pub fn read(text: &str) -> Option<Self> {
        let text = trim(text);
        if text.is_empty() || text.contains(['\r', '\n']) || is_pairing_link(text) {
            return None;
        }
        let typed = Typed::read(text);
        let known = ["tcp", "http", "https", "ws", "wss"];
        if typed
            .scheme
            .as_deref()
            .is_some_and(|it| !known.contains(&it))
        {
            return None;
        }
        let not_in_host = |it: char| is_space(it) || matches!(it, '[' | ']' | '@');
        if typed.host.is_empty() || typed.host.contains(not_in_host) {
            return None;
        }
        let port = match &typed.port {
            Some(port) => Some(valid_port(port)?.to_string()),
            None => typed.default_port().map(str::to_owned),
        };
        let use_tls = typed.use_tls();
        let password = if typed.scheme.as_deref() == Some("tcp") {
            // This is a whole address of Paseo's. Without a password in it, there is none.
            Some(typed.password.clone().unwrap_or_default())
        } else {
            typed.password.clone()
        };
        let only_slashes = !typed.path.is_empty() && typed.path.bytes().all(|it| it == b'/');
        let tidies_host =
            only_slashes || (typed.path.is_empty() && typed.is_ipv6 && text.starts_with('['));
        if port.is_none() && use_tls.is_none() && password.is_none() && !tidies_host {
            return None;
        }
        Some(Self {
            host: typed.host,
            port,
            use_tls,
            password,
        })
    }
}

/// The fields of the form, after what was typed into the one for the host had its say.
pub(crate) struct Draft {
    pub typed: Typed,
    pub port: String,
    pub use_tls: bool,
    pub password: String,
}

impl Draft {
    pub fn new(host: &str, port: &str, use_tls: bool, password: &str) -> Self {
        let typed = Typed::read(host);
        let port = typed.typed_port().or(typed.default_port()).unwrap_or(port);
        Self {
            port: trim(port).to_owned(),
            // Here `tcp` alone doesn't turn TLS off.
            use_tls: match typed.scheme.as_deref() {
                Some("https" | "wss") => true,
                Some("http" | "ws") => false,
                _ => typed.ssl.unwrap_or(use_tls),
            },
            password: typed
                .password
                .clone()
                .unwrap_or_else(|| password.to_owned()),
            typed,
        }
    }

    pub fn to_uri(&self) -> Result<String, NotATcpUri> {
        if self.typed.host.is_empty() {
            return Err(NotATcpUri::NoHostInForm);
        }
        let endpoint = Endpoint {
            host: self.typed.host.clone(),
            port: valid_port(&self.port).ok_or(NotATcpUri::BadPortInForm)?,
            is_ipv6: self.typed.is_ipv6,
        };
        let password = Some(&*self.password).filter(|it| !it.is_empty());
        write(&endpoint, self.use_tls, password)
    }
}
