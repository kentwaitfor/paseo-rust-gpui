//! What a person wants to be told.

use serde_json::{Value, json};

/// Something that happens to an agent or in a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happening {
    AgentPermission,
    AgentError,
    AgentFinished,
    TerminalNeedsInput,
    TerminalFinished,
}

impl Happening {
    pub const ALL: [Self; 5] = [
        Self::AgentPermission,
        Self::AgentError,
        Self::AgentFinished,
        Self::TerminalNeedsInput,
        Self::TerminalFinished,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AgentPermission => "agentPermission",
            Self::AgentError => "agentError",
            Self::AgentFinished => "agentFinished",
            Self::TerminalNeedsInput => "terminalNeedsInput",
            Self::TerminalFinished => "terminalFinished",
        }
    }
}

/// Which plugins may tell something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugins {
    pub are_on: bool,
    /// Their IDs, each once and sorted as JavaScript does.
    muted: Vec<String>,
}

impl Plugins {
    pub fn muted(&self) -> &[String] {
        &self.muted
    }

    pub fn mute(&mut self, id: &str, is_muted: bool) {
        self.muted.retain(|muted| muted != id);
        if is_muted {
            self.muted.push(id.to_owned());
        }
        self.sort();
    }

    fn sort(&mut self) {
        self.muted
            .sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        self.muted.dedup();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notifications {
    pub are_on: bool,
    /// Whether a message to a phone says nothing of what it is about.
    pub hides_previews: bool,
    /// In the order of [`Happening::ALL`].
    told: [bool; 5],
    pub plugins: Plugins,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            are_on: true,
            hides_previews: false,
            told: [true, true, false, true, false],
            plugins: Plugins {
                are_on: true,
                muted: Vec::new(),
            },
        }
    }
}

impl Notifications {
    pub const fn tells(&self, what: Happening) -> bool {
        self.told[what as usize]
    }

    pub const fn tell(&mut self, what: Happening, is_told: bool) {
        self.told[what as usize] = is_told;
    }

    /// Whatever is missing or no good is as if nobody chose.
    pub(crate) fn read(value: &Value) -> Self {
        let mut own = Self::default();
        let take = |own: &mut bool, value: &Value| *own = value.as_bool().unwrap_or(*own);
        take(&mut own.are_on, &value["enabled"]);
        take(&mut own.hides_previews, &value["hidePreviews"]);
        for (told, what) in own.told.iter_mut().zip(Happening::ALL) {
            take(told, &value["events"][what.as_str()]);
        }
        let plugins = &value["plugins"];
        take(&mut own.plugins.are_on, &plugins["enabled"]);
        let muted = plugins["muted"].as_array().into_iter().flatten();
        let muted = muted.filter_map(Value::as_str).map(str::trim);
        own.plugins.muted = muted
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .collect();
        own.plugins.sort();
        own
    }

    pub(crate) fn to_value(&self) -> Value {
        let events = Happening::ALL.map(|what| (what.as_str().to_owned(), self.tells(what).into()));
        json!({
            "enabled": self.are_on,
            "hidePreviews": self.hides_previews,
            "events": Value::Object(events.into_iter().collect()),
            "plugins": { "enabled": self.plugins.are_on, "muted": self.plugins.muted },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As in the original's tests.
    #[test]
    fn what_is_no_good_is_as_if_nobody_chose() {
        for value in [json!(null), json!("invalid"), json!([1]), json!({})] {
            assert_eq!(Notifications::read(&value), Notifications::default());
        }
        let read = Notifications::read(&json!({
            "enabled": "invalid",
            "hidePreviews": "nope",
            "events": { "agentFinished": true, "agentError": "nope" },
            "plugins": { "enabled": true, "muted": ["  zeta ", "", 42, "alpha", "zeta"] },
        }));
        assert_eq!(
            read.to_value(),
            json!({
                "enabled": true,
                "hidePreviews": false,
                "events": {
                    "agentPermission": true,
                    "agentError": true,
                    "agentFinished": true,
                    "terminalNeedsInput": true,
                    "terminalFinished": false,
                },
                "plugins": { "enabled": true, "muted": ["alpha", "zeta"] },
            })
        );
    }

    #[test]
    fn a_plugin_is_muted_once() {
        let mut own = Notifications::default();
        for id in ["b", "a", "b"] {
            own.plugins.mute(id, true);
        }
        assert_eq!(own.plugins.muted(), ["a", "b"]);
        own.plugins.mute("a", false);
        assert_eq!(own.plugins.muted(), ["b"]);
        assert_eq!(Notifications::read(&own.to_value()), own);
    }
}
