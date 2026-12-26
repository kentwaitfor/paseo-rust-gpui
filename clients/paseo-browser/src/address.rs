//! What a person types where the address is, and where a page may go.

use std::fmt;

use serde::{Deserialize, Serialize};
use url::Url;

/// Where a tab is, always with a scheme. It need not be an address that the tab can go to: see [`Address::refused`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Address(String);

/// Why a tab does not go to an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    NoAddress,
    /// With its colon, such as `file:`.
    Scheme(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAddress => to.write_str("Invalid browser URL"),
            Self::Scheme(scheme) => write!(to, "Blocked unsupported browser URL: {scheme}"),
        }
    }
}

impl Address {
    pub const BLANK: &str = "about:blank";

    pub fn blank() -> Self {
        Self(Self::BLANK.into())
    }

    /// What somebody means by a text. The machine at hand and plain numbers get `http`, and the rest `https`.
    pub fn meant_by(text: &str) -> Self {
        let text = text.trim();
        Self(if text.is_empty() {
            "https://example.com".into()
        } else if is_near(text) {
            format!("http://{text}")
        } else if has_scheme(text) {
            text.into()
        } else if text.starts_with("//") {
            format!("https:{text}")
        } else {
            format!("https://{text}")
        })
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_blank(&self) -> bool {
        self.0 == Self::BLANK
    }

    /// What stands where a person types the address.
    pub fn typed(&self) -> &str {
        if self.is_blank() { "" } else { &self.0 }
    }

    /// Only pages from the web may be in a tab.
    pub fn refused(&self) -> Option<Refused> {
        let Ok(url) = Url::parse(&self.0) else {
            return Some(Refused::NoAddress);
        };
        let is_allowed = matches!(url.scheme(), "http" | "https") || url.as_str() == Self::BLANK;
        (!is_allowed).then(|| Refused::Scheme(format!("{}:", url.scheme())))
    }

    /// The name of its host, or all of it if it has none.
    pub(crate) fn place(&self) -> String {
        let host = Url::parse(&self.0)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned));
        host.filter(|host| !host.is_empty())
            .unwrap_or_else(|| self.0.clone())
    }
}

/// Whether it starts with `localhost` or a number of a host, without a scheme.
fn is_near(text: &str) -> bool {
    let end = text.find(['/', '?', '#']).unwrap_or(text.len());
    let host = &text[..end];
    let (host, port) = match host.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, Some(port)),
        _ => (host, None),
    };
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let is_v4 = || {
        let parts: Vec<_> = host.split('.').collect();
        parts.len() == 4 && parts.iter().all(|part| part.len() <= 3 && is_number(part))
    };
    let is_v6 = || {
        let inner = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'));
        let of_v6 = |byte: u8| byte.is_ascii_hexdigit() || matches!(byte, b':' | b'.');
        inner.is_some_and(|inner| !inner.is_empty() && inner.bytes().all(of_v6))
    };
    port.is_none_or(is_number) && (host == "localhost" || is_v4() || is_v6())
}

fn has_scheme(text: &str) -> bool {
    text.split_once(':').is_some_and(|(scheme, _)| {
        let of_scheme =
            |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-');
        scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme.bytes().all(of_scheme)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meant(text: &str) -> String {
        Address::meant_by(text).0
    }

    #[test]
    fn what_is_near_gets_http() {
        assert_eq!(meant("localhost:8081"), "http://localhost:8081");
        assert_eq!(meant("localhost/path"), "http://localhost/path");
        assert_eq!(meant("127.0.0.1:3000/path"), "http://127.0.0.1:3000/path");
        assert_eq!(meant("192.168.0.8"), "http://192.168.0.8");
        assert_eq!(meant("[::1]:5173"), "http://[::1]:5173");
        assert_eq!(meant("[::1]"), "http://[::1]");
        assert_eq!(meant("localhost?a:b"), "http://localhost?a:b");
    }

    #[test]
    fn the_rest_gets_https_unless_it_says_more() {
        assert_eq!(meant(" example.com "), "https://example.com");
        assert_eq!(meant("//example.com/path"), "https://example.com/path");
        assert_eq!(meant("http://localhost:8081"), "http://localhost:8081");
        assert_eq!(
            meant("file:///tmp/example.html"),
            "file:///tmp/example.html"
        );
        assert_eq!(meant("localhosts"), "https://localhosts");
        // As in Paseo, a name with a port counts as a scheme.
        assert_eq!(meant("example.com:80"), "example.com:80");
        assert_eq!(meant("localhost:port"), "localhost:port");
        assert_eq!(meant("  "), "https://example.com");
    }

    #[test]
    fn only_pages_from_the_web_are_allowed() {
        let refused = |text: &str| Address::meant_by(text).refused().map(|why| why.to_string());
        assert_eq!(refused("example.com"), None);
        assert_eq!(refused("about:blank"), None);
        assert_eq!(
            refused("file:///a").as_deref(),
            Some("Blocked unsupported browser URL: file:")
        );
        assert_eq!(
            refused("about:srcdoc").as_deref(),
            Some("Blocked unsupported browser URL: about:")
        );
        assert_eq!(
            refused("https://a b").as_deref(),
            Some("Invalid browser URL")
        );
    }
}
