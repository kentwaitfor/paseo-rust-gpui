//! What Antigravity writes down about a conversation. It keeps a file for each helper too, and only
//! there tells what a helper does.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Map, Value};
use url::Url;

use crate::adapters::program::Launch;

/// Longer lines are left out.
const LONGEST_LINE: usize = 8 * 1024 * 1024;
const CREATED: &str = "Created the following subagent:";

/// The folder where the program keeps its files. `None` if the agent runs on another machine.
pub fn folder(launch: &Launch) -> Option<PathBuf> {
    let words = &launch.arguments;
    let is_remote = |word: &String| {
        let flag = ["--remote-agent", "--remote_agent"];
        let Some(rest) = flag.iter().find_map(|flag| word.strip_prefix(flag)) else {
            return false;
        };
        match rest.strip_prefix('=') {
            Some(value) => !matches!(&*value.trim().to_lowercase(), "false" | "0"),
            None => rest.is_empty(),
        }
    };
    if words.iter().any(is_remote) {
        return None;
    }
    let variable = |name: &str| launch.variable(name).filter(|value| !value.is_empty());
    let home = variable("HOME").or_else(|| variable("USERPROFILE"));
    let home = PathBuf::from(home?);
    let main = flag(words, ["--gemini-dir", "--gemini_dir"]);
    let own = flag(words, ["--app-data-dir", "--app_data_dir"]);
    let folder = home.join(main.as_deref().unwrap_or(".gemini"));
    if let Some(own) = own {
        // An absolute path replaces the folder.
        return Some(folder.join(own));
    }
    let named = variable("ANTIGRAVITY_HOME").filter(|_| main.is_none());
    let named = named.and_then(|named| Some(named.to_str()?.trim().to_owned()));
    if let Some(named) = named.filter(|named| !named.is_empty()) {
        return std::path::absolute(named).ok();
    }
    Some(folder.join("antigravity-cli"))
}

/// The last value of a flag. `None` if it is empty.
fn flag(words: &[String], names: [&str; 2]) -> Option<String> {
    let mut found = None;
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if names.contains(&&**word) {
            found = words.next().map(String::as_str).or(found);
        } else if let Some((name, value)) = word.split_once('=')
            && names.contains(&name)
        {
            found = Some(value);
        }
    }
    let found = found.map(str::trim).filter(|value| !value.is_empty());
    found.map(Into::into)
}

/// Whether a conversation's name can be part of a path.
pub fn is_safe(session: &str) -> bool {
    !matches!(session, "" | "." | "..") && !session.contains(['/', '\\', '\0'])
}

pub fn file_of(folder: &Path, session: &str) -> PathBuf {
    let logs = folder.join("brain").join(session).join(".system_generated");
    logs.join("logs/transcript.jsonl")
}

pub fn local(address: &str) -> Option<PathBuf> {
    let address = Url::parse(address).ok()?;
    let is_file = address.scheme() == "file";
    is_file.then(|| address.to_file_path().ok()).flatten()
}

/// A file that the program adds lines to.
pub struct Transcript {
    file: PathBuf,
    read: u64,
    /// The beginning of a line that is not complete.
    rest: Vec<u8>,
}

impl Transcript {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            read: 0,
            rest: vec![],
        }
    }

    /// What was added since the last time. Lines that make no sense are left out.
    pub fn steps(&mut self) -> Vec<Value> {
        // The program may not have made the file yet.
        if let Err(error) = self.read_on()
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::debug!(%error, "could not read a transcript of Antigravity");
        }
        let Some(end) = self.rest.iter().rposition(|byte| *byte == b'\n') else {
            if self.rest.len() > LONGEST_LINE {
                self.rest.clear();
            }
            return vec![];
        };
        let rest = self.rest.split_off(end + 1);
        let whole = std::mem::replace(&mut self.rest, rest);
        let lines = whole.split(|byte| *byte == b'\n');
        let lines = lines.filter(|line| line.len() <= LONGEST_LINE);
        let steps = lines.filter_map(|line| {
            let line = String::from_utf8_lossy(line);
            serde_json::from_str(&line).ok()
        });
        steps.filter(Value::is_object).collect()
    }

    fn read_on(&mut self) -> std::io::Result<()> {
        let mut file = File::open(&self.file)?;
        let end = file.metadata()?.len();
        if end < self.read {
            self.read = 0;
            self.rest.clear();
        }
        file.seek(SeekFrom::Start(self.read))?;
        let more = file.take(end - self.read).read_to_end(&mut self.rest)?;
        self.read += more as u64;
        Ok(())
    }
}

/// The text of a step. Empty if it has none.
pub fn content(step: &Value) -> &str {
    step["content"].as_str().unwrap_or_default()
}

/// The tools that the agent called in a step, each with its name and what it got.
pub fn calls(step: &Value) -> Vec<(String, Value)> {
    let calls = step["tool_calls"].as_array().into_iter().flatten();
    let calls = calls.filter_map(Value::as_object);
    let calls = calls.map(|call| {
        let name = call.get("name").and_then(Value::as_str).unwrap_or("tool");
        let input = call.get("args").and_then(Value::as_object);
        let input = input.into_iter().flatten();
        let input: Map<_, _> = input
            .map(|(name, value)| (name.clone(), decoded(value)))
            .collect();
        (name.into(), input.into())
    });
    calls.collect()
}

/// The program writes each value as JSON in a text, and cuts off the long ones.
fn decoded(value: &Value) -> Value {
    let Some(text) = value.as_str() else {
        return value.clone();
    };
    if let Ok(value) = serde_json::from_str(text) {
        return value;
    }
    match text.strip_prefix('"') {
        Some(cut) => beginning(cut).into(),
        None => text.into(),
    }
}

/// What can be read of a JSON text without its end.
fn beginning(cut: &str) -> String {
    let mut found: Vec<u16> = vec![];
    let mut rest = cut.chars();
    while let Some(char) = rest.next() {
        let char = match char {
            '\\' => match rest.next() {
                None => break,
                Some('u') => {
                    let code: String = rest.by_ref().take(4).collect();
                    let is_whole = code.len() == 4 && code.chars().all(|c| c.is_ascii_hexdigit());
                    let Some(code) = u16::from_str_radix(&code, 16).ok().filter(|_| is_whole)
                    else {
                        break;
                    };
                    found.push(code);
                    continue;
                }
                Some('b') => '\u{8}',
                Some('f') => '\u{c}',
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some(other) => other,
            },
            other => other,
        };
        found.extend(char.encode_utf16(&mut [0; 2]).iter());
    }
    String::from_utf16_lossy(&found)
}

/// Splits what a tool gave from the lines above it, which tell when it ran.
fn split_times(text: &str) -> (&str, &str) {
    let mut rest = text;
    while rest.starts_with("Created At: ") || rest.starts_with("Completed At: ") {
        let Some(end) = rest.find('\n') else { break };
        rest = &rest[end + 1..];
    }
    text.split_at(text.len() - rest.len())
}

/// What a tool gave.
pub fn output(step: &Value) -> &str {
    split_times(content(step)).1
}

pub fn time(text: &str) -> Option<Timestamp> {
    text.trim().parse().ok()
}

fn made_at(step: &Value) -> Option<Timestamp> {
    time(step["created_at"].as_str()?)
}

/// When a tool was done.
pub fn done_at(step: &Value) -> Option<Timestamp> {
    let (times, _) = split_times(content(step));
    let named = |name: &str| {
        let mut lines = times.lines();
        time(lines.find_map(|line| line.strip_prefix(name))?)
    };
    let known = named("Completed At:").or_else(|| named("Created At:"));
    known.or_else(|| made_at(step))
}

/// A message that the program gave to an agent.
pub struct Message<'a> {
    pub sender: &'a str,
    pub at: Option<Timestamp>,
    pub body: &'a str,
}

/// `None` if the step is none, or nobody sent it.
pub fn message(step: &Value) -> Option<Message<'_>> {
    if step["type"] != "SYSTEM_MESSAGE" {
        return None;
    }
    let text = content(step);
    let body = text.split_once("content=").map_or(text, |(_, body)| {
        let end = body.find("</SYSTEM_MESSAGE>");
        &body[..end.unwrap_or(body.len())]
    });
    Some(Message {
        sender: field(text, "sender=")?,
        at: field(text, "timestamp=")
            .and_then(time)
            .or_else(|| made_at(step)),
        body: body.trim(),
    })
}

fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(name).find_map(|(at, _)| {
        if text[..at].ends_with(is_word) {
            return None;
        }
        let rest = &text[at + name.len()..];
        let end = rest.find(|c: char| c.is_whitespace() || c == ']');
        Some(&rest[..end.unwrap_or(rest.len())]).filter(|value| !value.is_empty())
    })
}

/// The helper that has nothing more to do, if the message says so.
pub fn idle<'a>(message: &Message<'a>) -> Option<&'a str> {
    if message.sender != "system" {
        return None;
    }
    let rest = message.body.strip_suffix('.').unwrap_or(message.body);
    let mut words = rest.split_whitespace();
    let is_it = words.next() == Some("Subagent");
    let id = words.next().filter(|_| is_it)?;
    words.eq(["has", "gone", "idle"]).then_some(id)
}

/// What the user, or the agent above, asked a helper.
pub fn asked(step: &Value) -> &str {
    let text = content(step);
    let inside = text.split_once("<USER_REQUEST>");
    let inside = inside.and_then(|(_, rest)| Some(rest.split_once("</USER_REQUEST>")?.0));
    inside.unwrap_or(text).trim()
}

/// A helper that a tool made.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    pub conversation_id: String,
    pub log_absolute_uri: Option<String>,
    pub workspace_uris: Option<Vec<String>>,
}

pub fn made(output: &str) -> Option<Made> {
    let (_, rest) = output.split_once(CREATED)?;
    let from = rest.find('{')?;
    // More can follow after it.
    let mut found = serde_json::Deserializer::from_str(&rest[from..]).into_iter();
    let made: Made = found.next()?.ok()?;
    is_safe(&made.conversation_id).then_some(made)
}

/// The helpers in a list that have nothing to do.
pub fn idle_ones(output: &str) -> Vec<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Listed {
        conversation_id: String,
        state: Option<String>,
    }
    let list = || {
        let count = output.strip_prefix("You have ")?;
        let (count, rest) = count.split_once(" active subagent(s):")?;
        count.parse::<u64>().ok()?;
        let rest = rest.strip_prefix('\r').unwrap_or(rest).strip_prefix('\n')?;
        serde_json::from_str::<Vec<Listed>>(rest.lines().next()?.trim()).ok()
    };
    let list = list().unwrap_or_default().into_iter();
    let idle = list.filter(|one| one.state.as_deref() == Some("idle"));
    idle.map(|one| one.conversation_id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_value_that_was_cut_off_shows_its_beginning() {
        let cut = |text: &str| decoded(&text.into());
        assert_eq!(cut(r#""a \"b\" \u00e9 \u00"#), "a \"b\" é ");
        assert_eq!(cut("[1]"), json!([1]));
        assert_eq!(cut("plain"), "plain");
    }

    #[test]
    fn a_file_is_read_line_by_line() {
        let name = format!("paseo-transcript-{}", uuid::Uuid::new_v4());
        let file = std::env::temp_dir().join(name);
        let mut transcript = Transcript::new(file.clone());
        assert!(transcript.steps().is_empty());
        std::fs::write(&file, "{\"a\":1}\nnot JSON\n{\"a\"").unwrap();
        assert_eq!(transcript.steps(), [json!({ "a": 1 })]);
        std::fs::write(&file, "{\"a\":1}\nnot JSON\n{\"a\":2}\n").unwrap();
        assert_eq!(transcript.steps(), [json!({ "a": 2 })]);
        // The program began again.
        std::fs::write(&file, "{\"a\":3}\n").unwrap();
        assert_eq!(transcript.steps(), [json!({ "a": 3 })]);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn flags_say_where_the_files_are() {
        let words = |words: &[&str]| {
            words
                .iter()
                .map(|word| word.to_string())
                .collect::<Vec<_>>()
        };
        let names = ["--app-data-dir", "--app_data_dir"];
        assert_eq!(flag(&words(&["--app-data-dir", "x"]), names).unwrap(), "x");
        let twice = words(&["--app-data-dir=x", "--app_data_dir=y"]);
        assert_eq!(flag(&twice, names).unwrap(), "y");
        assert_eq!(flag(&words(&["--app-data-dir="]), names), None);
    }
}
