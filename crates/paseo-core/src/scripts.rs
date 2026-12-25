//! The scripts and services of a workspace: what its project configures, and what runs.

use std::fmt;
use std::ops::RangeInclusive;

use serde_json::Value;

mod environment;
mod ports;
mod runs;
mod shown;

pub use environment::{NameClash, of_service, tell_apart};
pub use ports::{Draft, PortError, Ports, TRIES};
pub use runs::{Health, Probe, Run, Runs, Stage, Work};
pub use shown::{Shown, show};

/// Where a service listens. Paseo takes any whole number from `paseo.json`, so this may be no real
/// port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Port(pub i64);

impl Port {
    /// `None` if nothing can listen there.
    pub fn real(self) -> Option<u16> {
        u16::try_from(self.0).ok().filter(|port| *port > 0)
    }
}

impl fmt::Display for Port {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A script in `paseo.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    pub command: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// It runs once, in a terminal that stays.
    Script,
    /// It goes on and listens on a port, which Paseo chooses if the project does not.
    Service { port: Option<Port> },
}

/// The scripts in a checked `paseo.json`, by name.
pub fn configured(config: &Value) -> Vec<(String, Script)> {
    let scripts = config["scripts"].as_object().into_iter().flatten();
    let scripts = scripts.filter_map(|(name, entry)| {
        let command = entry.get("command")?.as_str()?.trim();
        let kind = match entry.get("type").and_then(Value::as_str) {
            Some("service") => Kind::Service {
                port: entry.get("port").and_then(Value::as_i64).map(Port),
            },
            _ => Kind::Script,
        };
        let script = Script {
            command: command.to_owned(),
            kind,
        };
        (!command.is_empty()).then(|| (name.clone(), script))
    });
    scripts.collect()
}

/// How Paseo chooses a port.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PortSource {
    /// This program prints it.
    Program(String),
    Range(RangeInclusive<u16>),
    #[default]
    Any,
}

impl PortSource {
    /// From checked settings.
    pub fn read(settings: &Value) -> Self {
        if let Some(program) = settings.get("portScript").and_then(Value::as_str) {
            return Self::Program(program.to_owned());
        }
        let range = settings.get("range").and_then(Value::as_str);
        let range = range.and_then(|range| range.split_once('-'));
        let range = range.and_then(|(first, last)| Some(first.parse().ok()?..=last.parse().ok()?));
        range.map_or(Self::Any, Self::Range)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_entries_with_a_command_are_scripts() {
        let config = json!({ "scripts": {
            "test": { "command": " npm test ", "port": 1 },
            "web": { "type": "service", "command": "serve", "port": 3000 },
            "api": { "type": "service", "command": "api", "port": "3001" },
            "blank": { "command": " " },
            "odd": { "command": 1 },
            "none": {},
        } });
        let script = |command: &str, kind| Script {
            command: command.into(),
            kind,
        };
        let service = |port| Kind::Service { port };
        let expected = [
            ("test", script("npm test", Kind::Script)),
            ("web", script("serve", service(Some(Port(3000))))),
            ("api", script("api", service(None))),
        ];
        let expected = expected.map(|(name, script)| (name.to_owned(), script));
        assert_eq!(configured(&config), expected);
        assert!(configured(&json!({})).is_empty());
    }

    #[test]
    fn a_program_goes_before_a_range() {
        let both = json!({ "range": "1-2", "portScript": "p" });
        assert_eq!(PortSource::read(&both), PortSource::Program("p".into()));
        let range = json!({ "range": "1-2" });
        assert_eq!(PortSource::read(&range), PortSource::Range(1..=2));
        assert_eq!(PortSource::read(&Value::Null), PortSource::Any);
    }
}
