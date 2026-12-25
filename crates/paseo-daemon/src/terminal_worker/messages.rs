//! What the daemon and a worker say to each other.
//!
//! A worker can be older than the daemon that uses it. [`Hello`], [`Welcome`], [`Request::All`],
//! [`Request::Shutdown`] and the frames must therefore stay as they are for ever, so that every
//! daemon can end every worker. All other changes need a new [`VERSION`].

use std::time::Duration;

use paseo_screen::{Palette, Size};
use paseo_terminals::{
    Cut, Id, Lines, Listed, News, Opened, PaletteForm, Reported, Request as Opening, SizeForm,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::record::ProcessId;

/// What changes when a message changes. Paseo's own workers have higher numbers, so the two never
/// use each other's.
pub const VERSION: i64 = 1;
/// Makes a worker tell another version, for tests.
pub const VERSION_OVERRIDE: &str = "PASEO_TERMINAL_WORKER_PROTOCOL_OVERRIDE";

/// What a daemon can do with a worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Current,
    /// It can keep its terminals, but it gets no new ones.
    Previous,
    /// Too old to be used.
    Obsolete,
    /// From a later daemon, and maybe not even a number.
    Newer,
}

impl Fit {
    pub fn of(version: &Value) -> Self {
        match version.as_i64() {
            Some(VERSION) => Self::Current,
            Some(version) if version == VERSION - 1 => Self::Previous,
            Some(version) if version < VERSION => Self::Obsolete,
            _ => Self::Newer,
        }
    }
}

/// The first message of a daemon. The worker says nothing to anybody who does not know the secret.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub secret: String,
    pub protocol_version: i64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Welcome {
    pub pid: ProcessId,
}

/// Counts what a daemon asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Number(pub u64);

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    pub number: Number,
    pub request: Request,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Request {
    /// The token is what the terminal's programs show to report what they do. The next daemon needs
    /// it too.
    Open {
        terminal: Box<Opening>,
        token: String,
    },
    Input {
        terminal: Id,
        text: String,
    },
    Resize {
        terminal: Id,
        #[serde(with = "SizeForm")]
        size: Size,
    },
    Palette {
        terminal: Id,
        #[serde(with = "PaletteForm")]
        palette: Palette,
    },
    Rename {
        terminal: Id,
        title: String,
    },
    Report {
        terminal: Id,
        reported: Reported,
    },
    /// The user has seen it.
    Seen(Id),
    /// Takes a terminal away at once.
    Kill(Id),
    /// Answered when its program has ended.
    End {
        terminal: Id,
        limit: Duration,
        limit_of_force: Duration,
    },
    Cut {
        terminal: Id,
        history: Option<usize>,
    },
    Lines {
        terminal: Id,
        start: Option<i64>,
        end: Option<i64>,
    },
    All,
    /// Ends all terminals and the worker.
    Shutdown,
}

impl Request {
    /// What Paseo calls it. Users see it when the answer does not come.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Open { .. } => "createTerminal",
            Self::Input { .. } | Self::Resize { .. } | Self::Palette { .. } => "send",
            Self::Rename { .. } => "setTitle",
            Self::Report { .. } => "setActivity",
            Self::Seen(_) => "clearAttention",
            Self::Kill(_) => "killTerminal",
            Self::End { .. } => "killTerminalAndWait",
            Self::Cut { .. } => "replayTerminal",
            Self::Lines { .. } => "captureTerminal",
            Self::All => "listTerminals",
            Self::Shutdown => "shutdown",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reply {
    Done,
    Opened(Opened, Option<String>),
    /// Whether there is such a terminal.
    Renamed(bool),
    Cut(Option<Cut>),
    Lines(Lines),
    All(Vec<Known>),
}

/// A terminal for a daemon that did not open it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Known {
    pub listed: Listed,
    pub token: Option<String>,
}

/// What a worker says.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Said {
    News(News),
    Reply(Number, Result<Reply, String>),
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use serde_json::json;

    use super::*;

    /// If this fails, a message has changed. Then [`VERSION`] has to change too, unless the last
    /// release does not have this version yet.
    #[test]
    fn the_messages_are_those_of_this_version() {
        let id = || Id::new("t");
        let time = |time| serde_json::to_value(SystemTime::UNIX_EPOCH + time).unwrap();
        let seconds = Duration::from_secs(2);
        let size = Size::new(80, 24);
        let request = |request| serde_json::to_value::<Request>(request).unwrap();
        assert_eq!(request(Request::All), json!("all"));
        assert_eq!(request(Request::Shutdown), json!("shutdown"));
        assert_eq!(request(Request::Seen(id())), json!({"seen": "t"}));
        let end = Request::End {
            terminal: id(),
            limit: seconds,
            limit_of_force: seconds,
        };
        let limit = json!({"secs": 2, "nanos": 0});
        let expected = json!({"end": {"terminal": "t", "limit": limit, "limitOfForce": limit}});
        assert_eq!(request(end), expected);
        let palette = Palette::from_hex(Some("#010203"), Some("#040506"), Some("#070809"));
        let opening = Request::Open {
            terminal: Box::new(Opening {
                id: id(),
                cwd: "/c".into(),
                workspace: "w".into(),
                name: None,
                title: None,
                command: Some(("p".into(), vec!["a".into()])),
                environment: [("A".into(), "1".into())].into(),
                start: Default::default(),
                size,
                palette,
            }),
            token: "k".into(),
        };
        let expected = json!({"open": {"token": "k", "terminal": {
            "id": "t", "cwd": "/c", "workspace": "w", "name": null, "title": null,
            "command": ["p", ["a"]], "environment": {"A": "1"},
            "start": {"environment": {}, "cli": null}, "size": {"columns": 80, "rows": 24},
            "palette": {"foreground": [1, 2, 3], "background": [4, 5, 6], "cursor": [7, 8, 9]},
        }}});
        assert_eq!(request(opening), expected);

        let known = json!([{"token": "k", "listed": {
            "terminal": {"id": "t", "name": "n", "cwd": "/c", "workspace": "w", "process": 7,
                "created": time(seconds)},
            "title": null, "preamble": "",
            "activity": {"working": {"no": "needsInput"}, "since": time(seconds)},
        }}]);
        let cut = json!({"revision": 3, "saved":
            {"size": {"columns": 80, "rows": 24}, "history": 1, "output": "o", "preamble": "p"}});
        let all = [
            json!({"reply": [1, {"Ok": {"all": known}}]}),
            json!({"reply": [1, {"Ok": {"cut": cut}}]}),
            json!({"reply": [1, {"Ok": {"lines": {"lines": ["a"], "total": 1}}}]}),
            json!({"reply": [1, {"Err": "e"}]}),
            json!({"news": {"output":
                {"terminal": "t", "text": "x", "revision": 4, "preamble": ""}}}),
            json!({"news": {"exited": ["t", {"code": 0, "signal": null, "lastLines": []}]}}),
        ];
        for one in all {
            let said: Said = serde_json::from_value(one.clone()).unwrap();
            assert_eq!(serde_json::to_value(said).unwrap(), one);
        }
    }

    #[test]
    fn only_the_same_version_gets_new_terminals() {
        let fits = [
            (json!(1), Fit::Current),
            (json!(0), Fit::Previous),
            (json!(-1), Fit::Obsolete),
            (json!(8), Fit::Newer),
            (json!("next"), Fit::Newer),
        ];
        for (version, fit) in fits {
            assert_eq!(Fit::of(&version), fit, "{version}");
        }
    }
}
