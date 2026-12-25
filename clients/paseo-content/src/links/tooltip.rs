//! What a link says about itself while the mouse rests on it.

use super::address::Address;
use super::file::{file_url, is_external, starts_with_drive};
use crate::markdown::prepare::PENDING_LINK;

/// A link in a text, as it was written.
#[derive(Clone, Copy, Debug, Default)]
pub struct Written<'a> {
    pub url: &'a str,
    pub title: Option<&'a str>,
    /// What it says, if it is only text.
    pub text: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tooltip {
    pub title: Option<String>,
    pub destination: Option<String>,
}

impl Written<'_> {
    /// Whether it does nothing: it is not finished, or nobody may open it.
    pub fn is_inert(&self) -> bool {
        if self.url.is_empty() || self.url == PENDING_LINK {
            return true;
        }
        let is_file = file_url(self.url).is_some() || starts_with_drive(self.url);
        !is_file && Address::of(self.url) == Address::Blocked
    }

    /// What to show, unless it would only repeat the text. `known` is where the link leads, if somebody found out.
    pub fn tooltip(&self, known: Option<&str>) -> Option<Tooltip> {
        let address = match known {
            None if is_external(self.url) => Address::of(self.url),
            _ => Address::None,
        };
        let is_web = matches!(address, Address::Web(_));
        let destination = known.map(str::to_owned).or(match address {
            Address::Web(url) | Address::Internal { url, .. } | Address::Program { url, .. } => {
                Some(url)
            }
            Address::Blocked | Address::None => None,
        });
        let says_it = |text: Option<&str>, destination: &str| {
            let text = text.map(str::trim).filter(|text| !text.is_empty());
            text.is_some_and(|text| {
                text == self.url
                    || text == destination
                    || is_web
                        && matches!(Address::of(text), Address::Web(url) if url == destination)
            })
        };
        let title = self.title.map(str::trim).filter(|title| !title.is_empty());
        if known.is_none()
            && title.is_none()
            && destination
                .as_ref()
                .is_some_and(|destination| says_it(self.text, destination))
        {
            return None;
        }
        let destination = destination.filter(|destination| !says_it(title, destination));
        (title.is_some() || destination.is_some()).then(|| Tooltip {
            title: title.map(str::to_owned),
            destination,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(
        url: &str,
        title: Option<&str>,
        text: &str,
        known: Option<&str>,
    ) -> Option<(String, String)> {
        let written = Written {
            url,
            title,
            text: Some(text),
        };
        let Tooltip { title, destination } = written.tooltip(known)?;
        Some((title.unwrap_or_default(), destination.unwrap_or_default()))
    }

    fn both(title: &str, destination: &str) -> Option<(String, String)> {
        Some((title.to_owned(), destination.to_owned()))
    }

    #[test]
    fn it_says_only_what_the_text_does_not() {
        assert_eq!(
            shown("https://a.b", None, "here", None),
            both("", "https://a.b/")
        );
        assert_eq!(shown("https://a.b", None, "https://a.b", None), None);
        assert_eq!(shown("https://a.b", None, "https://A.b/", None), None);
        assert_eq!(
            shown("https://a.b", Some("A page"), "https://a.b", None),
            both("A page", "https://a.b/")
        );
        assert_eq!(
            shown("https://a.b", Some("https://a.b"), "here", None),
            both("https://a.b", "")
        );
        assert_eq!(shown("src/a.rs", None, "here", None), None);
        assert_eq!(
            shown("src/a.rs", None, "src/a.rs", Some("src/a.rs")),
            both("", "src/a.rs")
        );
        assert_eq!(shown("a.rs:10", None, "here", None), None);
    }

    #[test]
    fn links_to_programs_say_where_they_lead_too() {
        for url in ["vscode://file/tmp/a.ts", "paseo://h/srv-1/agent/agent-2"] {
            assert_eq!(shown(url, None, "here", None), both("", url));
        }
    }

    #[test]
    fn some_links_do_nothing() {
        let is_inert = |url| {
            Written {
                url,
                ..Written::default()
            }
            .is_inert()
        };
        for url in [
            "",
            PENDING_LINK,
            "javascript:alert(1)",
            "data:text/html,a",
            "paseo://nowhere",
        ] {
            assert!(is_inert(url), "{url}");
        }
        for url in [
            "https://a.b",
            "file:///a/b",
            "C:\\a",
            "src/a.rs",
            "mailto:me@example.com",
        ] {
            assert!(!is_inert(url), "{url}");
        }
    }
}
