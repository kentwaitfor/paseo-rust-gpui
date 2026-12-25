//! The lines of the log, in the two forms that Paseo writes with pino and pino-pretty.

use std::fmt::{Debug, Write as _};
use std::io::Write as _;

use jiff::ZonedDateTime;
use serde_json::{Map, Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

use crate::config::LogFormat;

/// The mark of what ends the daemon. The log always has it.
pub const FATAL: &str = "fatal";

/// Writes every event as one line on the error output.
pub struct LogLines {
    format: LogFormat,
    host: String,
}

impl LogLines {
    pub fn new(format: LogFormat) -> Self {
        let host = rustix::system::uname();
        Self {
            format,
            host: host.nodename().to_string_lossy().into_owned(),
        }
    }
}

impl<S: Subscriber> Layer<S> for LogLines {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut said = Said::default();
        event.record(&mut said);
        let line = Line {
            level: Rank::of(event),
            module: module(event.metadata().target()),
            said,
        };
        let now = ZonedDateTime::now();
        let text = match self.format {
            LogFormat::Json => line.json(&now, &self.host),
            LogFormat::Pretty => line.pretty(&now),
        };
        // Without anybody who reads it, there is nobody to tell.
        let _ = std::io::stderr().write_all(text.as_bytes());
    }
}

/// How important a line is, with the number that pino gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rank {
    Trace = 10,
    Debug = 20,
    Info = 30,
    Warn = 40,
    Error = 50,
    Fatal = 60,
}

impl Rank {
    fn of(event: &Event<'_>) -> Self {
        let about = event.metadata();
        match *about.level() {
            _ if about.target() == FATAL => Self::Fatal,
            Level::TRACE => Self::Trace,
            Level::DEBUG => Self::Debug,
            Level::INFO => Self::Info,
            Level::WARN => Self::Warn,
            Level::ERROR => Self::Error,
        }
    }

    fn in_color(self) -> &'static str {
        match self {
            Self::Trace => "\x1b[90mTRACE\x1b[39m",
            Self::Debug => "\x1b[34mDEBUG\x1b[39m",
            Self::Info => "\x1b[32mINFO\x1b[39m",
            Self::Warn => "\x1b[33mWARN\x1b[39m",
            Self::Error => "\x1b[31mERROR\x1b[39m",
            Self::Fatal => "\x1b[41mFATAL\x1b[49m",
        }
    }
}

/// The part of the daemon that says something, or the name of a library.
fn module(target: &str) -> Option<String> {
    if target == FATAL {
        return None;
    }
    let own = target.strip_prefix("paseo_daemon::");
    let last = own.and_then(|own| own.rsplit("::").next());
    Some(last.map_or_else(|| target.into(), |last| last.replace('_', "-")))
}

/// What an event says.
#[derive(Debug, Default)]
struct Said {
    message: String,
    error: Option<String>,
    fields: Map<String, Value>,
}

impl Said {
    fn text(&mut self, field: &Field, text: String) {
        match field.name() {
            "message" => self.message = text,
            "error" => self.error = Some(text),
            name => self.other(name, text),
        }
    }

    fn other(&mut self, name: &str, value: impl Into<Value>) {
        self.fields.insert(name.into(), value.into());
    }
}

impl Visit for Said {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.text(field, format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.text(field, value.into());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.other(field.name(), value);
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.other(field.name(), value);
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.other(field.name(), value);
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.other(field.name(), value);
    }
}

struct Line {
    level: Rank,
    module: Option<String>,
    said: Said,
}

impl Line {
    fn json(self, now: &ZonedDateTime, host: &str) -> String {
        let mut line = Map::new();
        line.insert("level".into(), (self.level as u8).into());
        line.insert("time".into(), now.timestamp().as_millisecond().into());
        line.insert("pid".into(), std::process::id().into());
        line.insert("hostname".into(), host.into());
        let Said {
            message,
            error,
            fields,
        } = self.said;
        line.extend(about(self.module, fields));
        if let Some(error) = error {
            // An error of Rust has no list of calls. This is what JavaScript writes for one without any.
            let stack = format!("Error: {error}");
            line.insert(
                "err".into(),
                json!({ "type": "Error", "message": error, "stack": stack }),
            );
        }
        line.insert("msg".into(), message.into());
        format!("{}\n", Value::Object(line))
    }

    fn pretty(self, now: &ZonedDateTime) -> String {
        let mut text = format!(
            "[{}] {}: \x1b[36m{}\x1b[39m \x1b[90m{}\x1b[39m\n",
            now.strftime("%H:%M:%S%.3f"),
            self.level.in_color(),
            self.said.message,
            Value::Object(about(self.module, self.said.fields)),
        );
        if let Some(error) = self.said.error {
            let stack = format!("Error: {error}").replace('\n', "\n          ");
            let _ = write!(
                text,
                "    err: {{\n      \"type\": \"Error\",\n      \"message\": {},\n      \"stack\":\n          {stack}\n    }}\n",
                Value::from(error),
            );
        }
        text
    }
}

fn about(module: Option<String>, fields: Map<String, Value>) -> Map<String, Value> {
    let mut all = Map::new();
    all.insert("daemonVersion".into(), env!("CARGO_PKG_VERSION").into());
    all.extend(module.map(|module| ("module".into(), module.into())));
    all.extend(fields);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION: &str = env!("CARGO_PKG_VERSION");

    fn line() -> Line {
        let fields = json!({ "root": "a \"b\"", "count": 2 });
        Line {
            level: Rank::Warn,
            module: module("paseo_daemon::project_configs"),
            said: Said {
                message: "cannot read it".into(),
                error: Some("bad\nthing".into()),
                fields: fields.as_object().unwrap().clone(),
            },
        }
    }

    fn now() -> ZonedDateTime {
        "2026-12-25T19:56:01.426+09:00[Asia/Tokyo]".parse().unwrap()
    }

    #[test]
    fn programs_read_the_same_fields_as_with_paseo() {
        let pid = std::process::id();
        assert_eq!(
            line().json(&now(), "box"),
            format!(
                r#"{{"level":40,"time":1798196161426,"pid":{pid},"hostname":"box","daemonVersion":"{VERSION}","module":"project-configs","root":"a \"b\"","count":2,"err":{{"type":"Error","message":"bad\nthing","stack":"Error: bad\nthing"}},"msg":"cannot read it"}}"#
            ) + "\n"
        );
    }

    #[test]
    fn people_read_the_same_lines_as_with_paseo() {
        let first = format!(
            "[19:56:01.426] \x1b[33mWARN\x1b[39m: \x1b[36mcannot read it\x1b[39m \x1b[90m{{\"daemonVersion\":\"{VERSION}\",\"module\":\"project-configs\",\"root\":\"a \\\"b\\\"\",\"count\":2}}\x1b[39m\n"
        );
        let error = r#"    err: {
      "type": "Error",
      "message": "bad\nthing",
      "stack":
          Error: bad
          thing
    }
"#;
        assert_eq!(line().pretty(&now()), first + error);
    }

    #[test]
    fn a_line_says_who_wrote_it() {
        let named = |target| module(target).unwrap_or_default();
        assert_eq!(named("paseo_daemon::adapters::codex"), "codex");
        assert_eq!(named("hyper::client"), "hyper::client");
        assert_eq!(named("paseo_daemon"), "paseo_daemon");
        assert_eq!(named(FATAL), "");
    }
}
