//! What the daemon writes to its log, and where the log is.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

use super::{FILE, open_file};

const NAME: &str = "daemon.log";
/// Ten megabytes.
const LARGEST: &str = "10m";
/// How many full files are kept besides the current one.
const KEPT: NonZeroU32 = NonZeroU32::new(3).unwrap();

/// The least important events that are written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    #[default]
    Info,
    Warn,
    Error,
    /// Only what ends the daemon.
    Fatal,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    #[default]
    Json,
    /// For people, in color.
    Pretty,
}

/// What the worker writes. The supervisor puts it into the file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LogStyle {
    pub level: LogLevel,
    pub format: LogFormat,
}

/// The file that the supervisor writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogPlace {
    pub path: PathBuf,
    /// A file with so many bytes is put aside.
    pub largest: u64,
    pub kept: NonZeroU32,
}

/// The part of `config.json`. Whatever it does not know stops the start.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Saved {
    #[serde(deserialize_with = "given")]
    level: Option<LogLevel>,
    #[serde(deserialize_with = "given")]
    format: Option<LogFormat>,
    #[serde(deserialize_with = "section")]
    console: Option<Console>,
    #[serde(deserialize_with = "section")]
    file: Option<File>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Console {
    #[serde(deserialize_with = "given")]
    level: Option<LogLevel>,
    #[serde(deserialize_with = "given")]
    format: Option<LogFormat>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct File {
    /// Paseo reads it and does not use it.
    #[serde(rename = "level", deserialize_with = "given")]
    _level: Option<LogLevel>,
    #[serde(deserialize_with = "given")]
    path: Option<Text>,
    #[serde(deserialize_with = "section")]
    rotate: Option<Rotate>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Rotate {
    #[serde(deserialize_with = "given")]
    max_size: Option<Text>,
    #[serde(deserialize_with = "given")]
    max_files: Option<NonZeroU32>,
}

/// It is not empty.
#[derive(Debug, Deserialize)]
#[serde(try_from = "String")]
struct Text(String);

impl TryFrom<String> for Text {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.is_empty() {
            return Err("it is empty");
        }
        Ok(Self(text))
    }
}

/// A setting can be left out, but `null` is a mistake.
fn given<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

/// The same for a group of settings. A list is a mistake too.
fn section<'de, D: Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Option<T>, D::Error> {
    let settings = Map::deserialize(from)?;
    let read = serde_json::from_value(Value::Object(settings));
    read.map(Some).map_err(D::Error::custom)
}

fn read(saved: &Value) -> anyhow::Result<Saved> {
    let log = saved.get("log").map(section::<_, Saved>).transpose();
    let log = log.map(Option::flatten);
    Ok(log.context("config.json: log")?.unwrap_or_default())
}

/// Refuses settings that make no sense.
pub fn check(saved: &Value) -> anyhow::Result<()> {
    read(saved).map(drop)
}

/// A mistake in a variable counts as nothing.
fn from_variable<T: for<'de> Deserialize<'de>>(text: Option<String>) -> Option<T> {
    serde_json::from_value(text?.trim().to_lowercase().into()).ok()
}

impl LogStyle {
    /// Without a `config.json` that can be read it is the usual one, and somebody else tells the user.
    pub fn find(home: &Path, variable: impl Fn(&str) -> Option<String>) -> Self {
        let saved = open_file(&home.join(FILE)).ok().flatten();
        let saved = saved.and_then(|saved| read(&saved).ok());
        Self::of(&saved.unwrap_or_default(), variable)
    }

    fn of(saved: &Saved, variable: impl Fn(&str) -> Option<String>) -> Self {
        let own = saved.console.as_ref();
        let level = from_variable(variable("PASEO_LOG_CONSOLE_LEVEL"))
            .or_else(|| own?.level)
            .or_else(|| from_variable(everywhere(&variable)))
            .or(saved.level);
        let format = from_variable(variable("PASEO_LOG_CONSOLE_FORMAT"))
            .or_else(|| own?.format)
            .or_else(|| from_variable(variable("PASEO_LOG_FORMAT")))
            .or(saved.format);
        Self {
            level: level.unwrap_or_default(),
            format: format.unwrap_or_default(),
        }
    }
}

/// `PASEO_LOG` is the older name, and counts only without the other one.
fn everywhere(variable: impl Fn(&str) -> Option<String>) -> Option<String> {
    variable("PASEO_LOG_LEVEL").or_else(|| variable("PASEO_LOG"))
}

impl LogPlace {
    /// Where the log is if nobody says otherwise.
    pub fn usual(home: &Path) -> Self {
        Self {
            path: home.join(NAME),
            largest: 10 * 1024 * 1024,
            kept: KEPT,
        }
    }

    /// Without a `config.json` that can be read it is the usual one. The worker then says what is wrong.
    pub fn find(home: &Path, variable: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let saved = open_file(&home.join(FILE)).ok().flatten();
        let saved = saved.and_then(|saved| read(&saved).ok());
        Self::of(home, saved.unwrap_or_default(), variable)
    }

    /// Unlike with the other settings, the file counts before the variables. As in Paseo, `PASEO_LOG_FILE_PATH`,
    /// `PASEO_LOG_FILE_ROTATE_SIZE` and `PASEO_LOG_FILE_ROTATE_COUNT` do nothing.
    fn of(
        home: &Path,
        saved: Saved,
        variable: impl Fn(&str) -> Option<String>,
    ) -> anyhow::Result<Self> {
        let File { path, rotate, .. } = saved.file.unwrap_or_default();
        let Rotate {
            max_size,
            max_files,
        } = rotate.unwrap_or_default();
        let largest = max_size
            .map(|Text(size)| size)
            .or_else(|| variable("PASEO_LOG_ROTATE_SIZE"))
            .unwrap_or_else(|| LARGEST.into());
        let largest = bytes(largest.trim())
            .with_context(|| format!("log.file.rotate.maxSize: {largest:?} is not a size"))?;
        let count = || leading_number(variable("PASEO_LOG_ROTATE_COUNT")?.trim());
        Ok(Self {
            path: match path {
                Some(Text(path)) => home.join(path),
                None => home.join(NAME),
            },
            largest,
            kept: max_files.or_else(count).unwrap_or(KEPT),
        })
    }
}

/// Such as `10m`. A number alone means megabytes.
fn bytes(size: &str) -> Option<u64> {
    let end = size.find(|letter: char| !letter.is_ascii_digit());
    let (number, unit) = size.split_at(end.unwrap_or(size.len()));
    let unit = match unit.trim_start() {
        "b" | "B" => 1,
        "k" | "K" => 1 << 10,
        "" | "m" | "M" => 1 << 20,
        "g" | "G" => 1 << 30,
        _ => return None,
    };
    let number: u64 = number.parse().ok()?;
    number.checked_mul(unit).filter(|size| *size > 0)
}

/// Whatever follows it does not count.
fn leading_number(text: &str) -> Option<NonZeroU32> {
    let end = text.find(|letter: char| !letter.is_ascii_digit());
    text[..end.unwrap_or(text.len())].parse().ok()
}

/// The settings that the variables decide, whatever the file says.
pub fn fixed(variable: impl Fn(&str) -> Option<String>) -> [(&'static str, bool); 8] {
    let level = |text| from_variable::<LogLevel>(text).is_some();
    let format = |name| from_variable::<LogFormat>(variable(name)).is_some();
    let says = |name| variable(name).is_some_and(|text| !text.trim().is_empty());
    let count = variable("PASEO_LOG_FILE_ROTATE_COUNT");
    let count = count.and_then(|text| text.trim().parse::<f64>().ok());
    [
        ("log.level", level(everywhere(&variable))),
        ("log.format", format("PASEO_LOG_FORMAT")),
        (
            "log.console.level",
            level(variable("PASEO_LOG_CONSOLE_LEVEL")),
        ),
        ("log.console.format", format("PASEO_LOG_CONSOLE_FORMAT")),
        ("log.file.level", level(variable("PASEO_LOG_FILE_LEVEL"))),
        ("log.file.path", says("PASEO_LOG_FILE_PATH")),
        (
            "log.file.rotate.maxSize",
            says("PASEO_LOG_FILE_ROTATE_SIZE"),
        ),
        (
            "log.file.rotate.maxFiles",
            count.is_some_and(|count| count > 0.0 && count.fract() == 0.0),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn variable(set: &[(&str, &str)], name: &str) -> Option<String> {
        let found = set.iter().find(|(known, _)| *known == name);
        found.map(|(_, text)| (*text).to_owned())
    }

    fn style(log: Value, set: &[(&str, &str)]) -> (LogLevel, LogFormat) {
        let saved = read(&json!({ "log": log })).unwrap();
        let style = LogStyle::of(&saved, |name| variable(set, name));
        (style.level, style.format)
    }

    #[test]
    fn what_is_said_about_the_output_counts_more() {
        use LogFormat::{Json, Pretty};
        use LogLevel::{Debug, Error, Info, Trace, Warn};
        assert_eq!(style(json!({}), &[]), (Info, Json));
        let both = json!({ "level": "warn", "format": "pretty" });
        assert_eq!(style(both, &[]), (Warn, Pretty));
        let own = json!({ "level": "warn", "console": { "level": "error" }, "file": { "level": "trace" } });
        assert_eq!(style(own.clone(), &[]), (Error, Json));
        assert_eq!(
            style(own.clone(), &[("PASEO_LOG_LEVEL", "debug")]),
            (Error, Json)
        );
        let set = [
            ("PASEO_LOG_CONSOLE_LEVEL", " DEBUG "),
            ("PASEO_LOG_FORMAT", "Pretty"),
        ];
        assert_eq!(style(own, &set), (Debug, Pretty));
        let old = ("PASEO_LOG", "trace");
        assert_eq!(style(json!({}), &[old]), (Trace, Json));
        // The newer name counts, also with a mistake.
        let mistake = ("PASEO_LOG_LEVEL", "loud");
        assert_eq!(style(json!({}), &[old, mistake]), (Info, Json));
    }

    #[test]
    fn wrong_settings_are_refused() {
        let wrong = |log: Value| format!("{:#}", check(&json!({ "log": log })).unwrap_err());
        assert!(wrong(json!({ "level": "loud" })).starts_with("config.json: log: unknown variant"));
        assert!(wrong(json!({ "colour": 1 })).contains("unknown field"));
        assert!(wrong(json!({ "file": { "path": "" } })).contains("it is empty"));
        wrong(json!({ "level": null }));
        wrong(json!({ "file": { "rotate": { "maxFiles": 0 } } }));
        wrong(json!([]));
        wrong(json!({ "console": [] }));
        check(&json!({})).unwrap();
        check(&json!({ "log": { "file": { "level": "fatal", "rotate": {} } } })).unwrap();
    }

    fn place(file: Value, set: &[(&str, &str)]) -> anyhow::Result<LogPlace> {
        let saved = read(&json!({ "log": { "file": file } })).unwrap();
        LogPlace::of(Path::new("/h"), saved, |name| variable(set, name))
    }

    #[test]
    fn the_file_has_a_place_and_a_size() {
        let is = |path: &str, largest, kept| LogPlace {
            path: path.into(),
            largest,
            kept: NonZeroU32::new(kept).unwrap(),
        };
        const M: u64 = 1024 * 1024;
        let usual = LogPlace::usual(Path::new("/h"));
        assert_eq!(place(json!({}), &[]).unwrap(), usual);
        assert_eq!(usual, is("/h/daemon.log", 10 * M, 3));
        let set = [
            ("PASEO_LOG_ROTATE_SIZE", " 50 K "),
            ("PASEO_LOG_ROTATE_COUNT", "8 files"),
            ("PASEO_LOG_FILE_PATH", "/elsewhere"),
        ];
        let own = place(json!({ "path": "logs/d.txt" }), &set).unwrap();
        assert_eq!(own, is("/h/logs/d.txt", 50 * 1024, 8));
        let saved = json!({ "path": "/var/d.log", "rotate": { "maxSize": "25", "maxFiles": 4 } });
        assert_eq!(place(saved, &set).unwrap(), is("/var/d.log", 25 * M, 4));
        for size in ["big", "0m", "1.5m", "1 mb", "-1m", "99999999999999g"] {
            let wrong = place(json!({ "rotate": { "maxSize": size } }), &[]);
            let wrong = wrong.unwrap_err().to_string();
            assert!(wrong.ends_with("is not a size"), "{wrong}");
        }
    }

    #[test]
    fn variables_can_decide_for_the_file() {
        let decided = |set: &[(&str, &str)]| -> Vec<_> {
            let all = fixed(|name| variable(set, name)).into_iter();
            all.filter(|(_, is_fixed)| *is_fixed)
                .map(|(path, _)| path)
                .collect()
        };
        assert!(decided(&[]).is_empty());
        let mistakes = [
            ("PASEO_LOG", "loud"),
            ("PASEO_LOG_FILE_PATH", " "),
            ("PASEO_LOG_FILE_ROTATE_COUNT", "1.5"),
        ];
        assert!(decided(&mistakes).is_empty());
        let set = [
            ("PASEO_LOG", "warn"),
            ("PASEO_LOG_FILE_PATH", "/a"),
            ("PASEO_LOG_FILE_ROTATE_COUNT", "2"),
        ];
        let paths = ["log.level", "log.file.path", "log.file.rotate.maxFiles"];
        assert_eq!(decided(&set), paths);
    }
}
