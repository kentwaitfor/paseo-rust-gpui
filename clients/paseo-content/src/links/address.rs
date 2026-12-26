//! Tells where an address leads, and which ones nobody may open from a text.

use url::Url;

/// These run a script, show a document of their own, or make a program on the computer do something.
const BLOCKED: [&str; 16] = [
    "javascript",
    "vbscript",
    "data",
    "blob",
    "about",
    "file",
    "smb",
    "afp",
    "nfs",
    "ms-msdt",
    "search-ms",
    "ms-appinstaller",
    "mhtml",
    "intent",
    "content",
    "android-app",
];

/// The scheme of links that open this app. Paseo's own would take links away from an installed Paseo.
pub const SCHEME: &str = "paseo-rs";

/// The agents' instructions come from Paseo and name its scheme, so a text may hold either.
const PASEO: &str = "paseo";

/// `scheme` is without its colon.
pub(super) fn is_blocked(scheme: &str) -> bool {
    BLOCKED.contains(&scheme)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    Web(String),
    /// Something in Paseo itself.
    Internal {
        url: String,
        place: Place,
    },
    /// Another program opens it.
    Program {
        url: String,
        scheme: String,
    },
    /// Nothing may open it.
    Blocked,
    /// It is no address. It may be the name of a file.
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Agent { server: String, agent: String },
    Workspace { server: String, workspace: String },
    Settings(Option<SettingsPage>),
    Sessions,
    Schedules,
    OpenProject,
    New,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Hosts,
    Appearance,
    Sidebar,
    Chat,
    Shortcuts,
    Notifications,
    About,
}

impl Address {
    pub fn of(text: &str) -> Self {
        let Ok(url) = Url::parse(text) else {
            return Self::None;
        };
        match url.scheme() {
            "http" | "https" => Self::Web(url.into()),
            SCHEME | PASEO => match place(&url) {
                Some(place) => Self::Internal {
                    url: url.into(),
                    place,
                },
                None => Self::Blocked,
            },
            scheme if is_blocked(scheme) => Self::Blocked,
            scheme => Self::Program {
                scheme: scheme.to_owned(),
                url: url.into(),
            },
        }
    }
}

fn place(url: &Url) -> Option<Place> {
    let is_plain = url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none_or(str::is_empty)
        && url.fragment().is_none_or(str::is_empty);
    if !is_plain {
        return None;
    }
    let segments: Vec<&str> = url
        .path()
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    match (url.host_str()?.to_lowercase().as_str(), segments.as_slice()) {
        ("h", [server, "agent", agent]) => Some(Place::Agent {
            server: decoded(server)?,
            agent: decoded(agent)?,
        }),
        ("h", [server, "workspace", workspace]) => Some(Place::Workspace {
            server: decoded(server)?,
            workspace: decoded(workspace)?,
        }),
        ("settings", []) => Some(Place::Settings(None)),
        ("settings", [page]) => {
            SettingsPage::of(&decoded(page)?).map(|page| Place::Settings(Some(page)))
        }
        ("sessions", []) => Some(Place::Sessions),
        ("schedules", []) => Some(Place::Schedules),
        ("open-project", []) => Some(Place::OpenProject),
        ("new", []) => Some(Place::New),
        _ => None,
    }
}

impl SettingsPage {
    fn of(name: &str) -> Option<Self> {
        Some(match name.to_lowercase().as_str() {
            "general" => Self::General,
            "hosts" => Self::Hosts,
            "appearance" => Self::Appearance,
            "sidebar" => Self::Sidebar,
            "chat" => Self::Chat,
            "shortcuts" => Self::Shortcuts,
            "notifications" => Self::Notifications,
            "about" => Self::About,
            _ => return None,
        })
    }
}

/// A part of a path without its escapes, unless one is wrong or nothing is left.
fn decoded(part: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(part.len());
    let mut rest = part.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        rest = after;
        if *first != b'%' {
            bytes.push(*first);
            continue;
        }
        let digits = std::str::from_utf8(after.get(..2)?).ok()?;
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        bytes.push(u8::from_str_radix(digits, 16).ok()?);
        rest = &after[2..];
    }
    let text = String::from_utf8(bytes).ok()?;
    let text = crate::characters::trim(&text);
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_lead_to_the_web_to_a_program_or_nowhere() {
        let web = |url: &str| Address::Web(url.to_owned());
        assert_eq!(
            Address::of("HTTPS://Example.com"),
            web("https://example.com/")
        );
        assert_eq!(
            Address::of("vscode://file/a"),
            Address::Program {
                url: "vscode://file/a".into(),
                scheme: "vscode".into()
            }
        );
        assert_eq!(Address::of("javascript:alert(1)"), Address::Blocked);
        assert_eq!(Address::of("file:///etc/hosts"), Address::Blocked);
        assert_eq!(Address::of("src/main.rs"), Address::None);
    }

    #[test]
    fn paseo_addresses_name_a_place_or_are_blocked() {
        let place = |url: &str| match Address::of(url) {
            Address::Internal { place, .. } => Some(place),
            address => {
                assert_eq!(address, Address::Blocked);
                None
            }
        };
        assert_eq!(
            place("paseo://h/one%20two/agent/three"),
            Some(Place::Agent {
                server: "one two".into(),
                agent: "three".into()
            })
        );
        assert_eq!(
            place("paseo://settings/Chat"),
            Some(Place::Settings(Some(SettingsPage::Chat)))
        );
        assert_eq!(place("paseo://settings"), Some(Place::Settings(None)));
        for url in [
            "paseo://pair#offer=1",
            "paseo://app/x",
            "paseo://h/a/agent",
            "paseo://h/%zz/agent/b",
            "paseo://new?x=1",
        ] {
            assert_eq!(place(url), None, "{url}");
            let own = url.replacen(PASEO, SCHEME, 1);
            assert_eq!(place(&own), None, "{own}");
        }
        let own = "PASEO-RS://H/one/workspace/two/";
        assert_eq!(
            place(own),
            Some(Place::Workspace {
                server: "one".into(),
                workspace: "two".into()
            })
        );
    }
}
