//! Which names a client may call this machine by. A web page can point a name of its own at it, so
//! the daemon does not answer to every name.

use std::net::IpAddr;

use indexmap::IndexSet;
use serde_json::{Value, json};

/// The names that the user added to the ones that are always right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostNames {
    All,
    /// One that starts with a dot also covers every name below it.
    These(Vec<String>),
}

/// `true`, or the names. What `variable` says is added to what `config.json` has.
pub(super) fn chosen(variable: Option<&str>, saved: &Value) -> Value {
    let daemon = &saved["daemon"];
    let saved = ["hostnames", "allowedHosts"].map(|name| &daemon[name]);
    let saved = saved.into_iter().find(|names| !names.is_null());
    let variable = variable.unwrap_or_default().trim();
    if saved == Some(&Value::Bool(true)) || variable.eq_ignore_ascii_case("true") {
        return true.into();
    }
    let saved = saved.and_then(Value::as_array).into_iter().flatten();
    let names = saved.filter_map(Value::as_str).chain(variable.split(','));
    let names: IndexSet<_> = names
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    json!(names)
}

impl HostNames {
    pub(super) fn of(chosen: &Value) -> Self {
        let Value::Array(names) = chosen else {
            return Self::All;
        };
        let names = names.iter().filter_map(Value::as_str);
        Self::These(names.map(str::to_lowercase).collect())
    }

    /// `host` is what a client sent, often with a port.
    pub fn allow(&self, host: &str) -> bool {
        let Some(name) = name_in(host) else {
            return false;
        };
        let is_added = |added: &String| match added.strip_prefix('.') {
            Some("") => false,
            Some(top) => name
                .strip_suffix(top)
                .is_some_and(|below| below.is_empty() || below.ends_with('.')),
            None => name == *added,
        };
        match self {
            Self::All => true,
            // An address is safe, because it is not a name that a page can own.
            Self::These(added) => {
                name == "localhost"
                    || name.ends_with(".localhost")
                    || name.parse::<IpAddr>().is_ok()
                    || added.iter().any(is_added)
            }
        }
    }
}

/// Without the port, and without the brackets of an IPv6 address.
fn name_in(host: &str) -> Option<String> {
    let host = host.trim();
    let name = match host.strip_prefix('[') {
        Some(address) => address.split_once(']')?.0,
        None => host.split(':').next()?,
    };
    let name = name.trim().to_lowercase();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn these(names: &[&str]) -> HostNames {
        HostNames::These(names.iter().map(|&name| name.into()).collect())
    }

    #[test]
    fn some_names_are_always_right() {
        let right = [
            "localhost:6869",
            " LOCALHOST ",
            "a.b.localhost",
            "127.0.0.1:6869",
            "192.168.1.5",
            "[::1]:6869",
            "[fe80::1]",
        ];
        for host in right {
            assert!(these(&[]).allow(host), "{host}");
        }
        for host in [
            "",
            ":6869",
            "[::1",
            "::1",
            "evil.example:6869",
            "localhost.evil.example",
        ] {
            assert!(!these(&[]).allow(host), "{host}");
        }
        assert!(HostNames::All.allow("evil.example:6869"));
        assert!(!HostNames::All.allow(" "));
    }

    #[test]
    fn a_dot_covers_the_names_below() {
        let names = these(&["mine", ".example.com", "."]);
        for host in [
            "mine:1",
            "example.com:1",
            "a.example.com",
            "A.b.Example.Com",
        ] {
            assert!(names.allow(host), "{host}");
        }
        for host in ["a.mine", "notexample.com", "example.com.evil.example", "a."] {
            assert!(!names.allow(host), "{host}");
        }
    }

    #[test]
    fn the_variable_adds_to_the_file() {
        let read =
            |variable, daemon| HostNames::of(&chosen(variable, &json!({ "daemon": daemon })));
        assert_eq!(read(None, json!({})), these(&[]));
        let saved = json!({ "hostnames": ["A ", ""], "allowedHosts": ["older"] });
        assert_eq!(
            read(Some(" b, ,.C"), saved.clone()),
            these(&["a", "b", ".c"])
        );
        assert_eq!(read(Some(" True "), saved), HostNames::All);
        assert_eq!(
            read(None, json!({ "allowedHosts": ["older"] })),
            these(&["older"])
        );
        assert_eq!(
            read(Some("b"), json!({ "allowedHosts": true })),
            HostNames::All
        );
        let newer = json!({ "hostnames": [], "allowedHosts": true });
        assert_eq!(read(None, newer), these(&[]));
    }
}
