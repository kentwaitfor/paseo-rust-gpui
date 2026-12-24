//! Finds the conversations that Claude Code saved. Each is a file with one JSON record a line, in
//! a folder named after the place where the conversation began.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use paseo_core::agents::Earlier;
use serde_json::Value;
use uuid::Uuid;

use super::background::tag;
use super::text::is_noise;
use crate::providers::{ProviderError, Search};

/// Files to read at the same time.
const READERS: usize = 4;
/// Files to look at, whatever the client asks for.
const MOST_FILES: usize = 500;
const LONGEST_NAME: usize = 200;
const LONGEST_PREVIEW: usize = 160;

/// The place of a conversation. `None` if Claude Code has none with this id.
///
/// The folder can be another one than the agent's, for example after the project moved.
pub fn find(config: &Path, cwd: &str, session: &str) -> io::Result<Option<PathBuf>> {
    let plain = !session.is_empty() && !session.contains(['/', '\\', '\0']);
    if !plain {
        return Ok(None);
    }
    let name = format!("{session}.jsonl");
    let expected = folder(config, cwd).join(&name);
    if expected.try_exists()? {
        return Ok(Some(expected));
    }
    let folders = match fs::read_dir(config.join("projects")) {
        Err(error) if is_missing(&error) => return Ok(None),
        folders => folders?,
    };
    for folder in folders {
        let file = folder?.path().join(&name);
        if file.is_file() {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

/// Where Claude Code keeps the conversations of a working folder.
fn folder(config: &Path, cwd: &str) -> PathBuf {
    let real = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.into());
    config
        .join("projects")
        .join(encode(&real.to_string_lossy()))
}

/// Names a folder as Claude Code does, which counts in UTF-16.
fn encode(path: &str) -> String {
    let plain = |unit: u16| match char::from_u32(unit.into()) {
        Some(c) if c.is_ascii_alphanumeric() => c,
        _ => '-',
    };
    let mut name: String = path.encode_utf16().map(plain).collect();
    if name.len() > LONGEST_NAME {
        let hash = path.encode_utf16().fold(0_i32, |hash, unit| {
            hash.wrapping_mul(31).wrapping_add(unit.into())
        });
        name.truncate(LONGEST_NAME);
        name.push('-');
        name.push_str(&base36(hash.unsigned_abs()));
    }
    name
}

fn base36(mut number: u32) -> String {
    let mut digits = vec![];
    loop {
        digits.extend(char::from_digit(number % 36, 36));
        number /= 36;
        if number == 0 {
            return digits.iter().rev().collect();
        }
    }
}

fn is_missing(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// The conversations that changed last, the newest first. This reads files, so do not call it
/// where others wait.
pub fn list(config: &Path, search: &Search) -> Result<Vec<Earlier>, ProviderError> {
    let refused =
        |error: &io::Error| ProviderError(format!("Cannot list Claude sessions: {error}"));
    let folders = match &search.cwd {
        Some(cwd) => vec![folder(config, cwd)],
        None => entries(&config.join("projects")).map_err(|error| refused(&error))?,
    };
    let mut files = vec![];
    let mut denied = None;
    for folder in folders {
        match entries(&folder) {
            Ok(found) => files.extend(found.into_iter().filter_map(changed)),
            Err(error) => {
                tracing::warn!(%error, "a folder of Claude conversations cannot be read");
                denied = Some(error);
            }
        }
    }
    if let (true, Some(error)) = (files.is_empty(), &denied) {
        return Err(refused(error));
    }
    files.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
    files.truncate(search.scan.min(MOST_FILES));
    let read = describe_all(&files);
    let failed = read.iter().filter_map(|read| read.as_ref().err());
    if let Some(error) = failed.clone().next()
        && failed.count() == read.len()
    {
        return Err(refused(error));
    }
    let mut found: Vec<_> = read.into_iter().filter_map(Result::ok).flatten().collect();
    found.truncate(search.limit);
    Ok(found)
}

/// What is in a folder. That is nothing if there is no such folder.
pub fn entries(folder: &Path) -> io::Result<Vec<PathBuf>> {
    match fs::read_dir(folder) {
        Err(error) if is_missing(&error) => Ok(vec![]),
        entries => entries?.map(|entry| Ok(entry?.path())).collect(),
    }
}

/// A conversation's file with the time of its last change.
fn changed(file: PathBuf) -> Option<(PathBuf, SystemTime)> {
    if file.extension()? != "jsonl" {
        return None;
    }
    let facts = fs::metadata(&file).ok()?;
    let at = facts.is_file().then(|| facts.modified().ok())??;
    Some((file, at))
}

/// Reads some files at the same time. The answers have the order of the files.
fn describe_all(files: &[(PathBuf, SystemTime)]) -> Vec<io::Result<Option<Earlier>>> {
    let next = AtomicUsize::new(0);
    let answers = Mutex::new(vec![]);
    std::thread::scope(|scope| {
        for _ in 0..READERS.min(files.len()) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some((file, at)) = files.get(index) else {
                        return;
                    };
                    let answer = describe(file, *at);
                    if let Err(error) = &answer {
                        tracing::warn!(%error, "a Claude conversation cannot be read");
                    }
                    let mut answers = answers.lock().unwrap_or_else(|broken| broken.into_inner());
                    answers.push((index, answer));
                }
            });
        }
    });
    let mut answers = answers
        .into_inner()
        .unwrap_or_else(|broken| broken.into_inner());
    answers.sort_by_key(|(index, _)| *index);
    answers.into_iter().map(|(_, answer)| answer).collect()
}

/// Calls `read` with every line of a file. A line that is not text is skipped.
pub fn lines(file: &Path, mut read: impl FnMut(&str)) -> io::Result<()> {
    let mut file = BufReader::with_capacity(64 * 1024, File::open(file)?);
    let mut line = vec![];
    while file.read_until(b'\n', &mut line)? > 0 {
        if let Ok(line) = std::str::from_utf8(&line) {
            read(line);
        }
        line.clear();
    }
    Ok(())
}

/// Reads the records of a file. Broken ones are left out.
pub fn records(file: &Path, mut read: impl FnMut(Value)) -> io::Result<()> {
    lines(file, |line| {
        if let Ok(record) = serde_json::from_str::<Value>(line)
            && record.is_object()
        {
            read(record);
        }
    })
}

/// What a list shows of a conversation. `None` if the file does not say where it belongs.
fn describe(file: &Path, at: SystemTime) -> io::Result<Option<Earlier>> {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    // A copied conversation begins with records that name the first one, so the file knows better.
    let named = Uuid::try_parse(&stem).is_ok().then(|| stem.into_owned());
    let mut session = named.clone();
    let mut cwd = None;
    let mut renamed = None;
    let mut summary = None;
    let mut first = None;
    let mut last = None;
    lines(file, |line| {
        // Most of a file is Claude's work, which is not worth taking apart.
        let telling = ["\"user\"", "\"custom-title\"", "\"ai-title\""]
            .iter()
            .any(|kind| line.contains(kind));
        let wanted = telling
            || (named.is_none() && line.contains("\"sessionId\""))
            || (cwd.is_none() && line.contains("\"cwd\""));
        if !wanted {
            return;
        }
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let kind = record["type"].as_str().unwrap_or_default();
        if is_true(&record["isSidechain"]) || (kind == "user" && is_own(&record)) {
            return;
        }
        if named.is_none()
            && let Some(id) = record["sessionId"]
                .as_str()
                .filter(|id| !id.trim().is_empty())
        {
            session = Some(id.to_owned());
        }
        if cwd.is_none() {
            cwd = record["cwd"].as_str().map(str::to_owned);
        }
        match kind {
            "custom-title" if record["customTitle"].is_string() => {
                renamed = trimmed(&record["customTitle"]);
            }
            "ai-title" if record["aiTitle"].is_string() => summary = trimmed(&record["aiTitle"]),
            "user" if record["origin"]["kind"] != "task-notification" => {
                if let Some(text) = prompt(&record["message"]) {
                    last = Some(preview(&text));
                    first.get_or_insert(text);
                }
            }
            _ => {}
        }
    })?;
    let (Some(id), Some(cwd)) = (session.filter(|id| !id.is_empty()), cwd) else {
        return Ok(None);
    };
    let unnamed = || format!("Claude session {}", id.chars().take(8).collect::<String>());
    let at = jiff::Timestamp::try_from(at).unwrap_or_default();
    Ok(Some(Earlier {
        title: Some(
            renamed
                .or(summary)
                .or_else(|| first.clone())
                .unwrap_or_else(unnamed),
        ),
        first_prompt: first.as_deref().map(preview),
        last_prompt: last,
        changed_at: format!("{at:.3}"),
        id,
        cwd,
    }))
}

/// The name that the user gave a conversation. Claude Code repeats it, and the last one counts.
pub fn given_name(file: &Path) -> io::Result<Option<String>> {
    let mut name = None;
    lines(file, |line| {
        if line.contains("\"custom-title\"")
            && let Ok(record) = serde_json::from_str::<Value>(line)
            && record["type"] == "custom-title"
            && !is_true(&record["isSidechain"])
        {
            name = trimmed(&record["customTitle"]).or(name.take());
        }
    })?;
    Ok(name)
}

/// Whether Claude Code wrote a record in the user's place.
pub fn is_own(record: &Value) -> bool {
    let marks = ["isSynthetic", "isMeta", "noCommandRan"];
    marks.iter().any(|mark| record[*mark] == true) || is_true(&record["toolUseResult"])
}

/// Whether JavaScript takes a value for true.
pub fn is_true(value: &Value) -> bool {
    !(value.is_null() || *value == false || *value == "" || *value == 0)
}

fn trimmed(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.into())
}

/// The user's words in a message.
fn prompt(message: &Value) -> Option<String> {
    let whole = message["content"].as_str().or(message["text"].as_str());
    if let Some(text) = whole {
        return words(text);
    }
    let blocks = message["content"].as_array()?;
    let texts = blocks.iter().filter_map(|block| block["text"].as_str());
    let mut texts = texts.filter(|text| !text.trim().is_empty() && !is_noise(text));
    words(texts.next()?)
}

/// What the user wrote. For one of Claude's commands that is only a part of the text.
pub fn words(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || is_noise(text) {
        return None;
    }
    if !(text.contains("<command-message>") && text.contains("</command-message>")) {
        return Some(text.into());
    }
    let name = tag(text, "command-name").or_else(|| tag(text, "command-message"))?;
    let slash = if name.starts_with('/') { "" } else { "/" };
    let rest = tag(text, "command-args").map(|rest| format!(" {rest}"));
    Some(format!("{slash}{name}{}", rest.unwrap_or_default()))
}

fn preview(text: &str) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    words.join(" ").chars().take(LONGEST_PREVIEW).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::adapters::files::TestFolder;

    fn save(config: &Path, cwd: &str, name: &str, records: &[Value]) -> PathBuf {
        let folder = folder(config, cwd);
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("{name}.jsonl"));
        let lines: String = records.iter().map(|record| format!("{record}\n")).collect();
        fs::write(&file, lines).unwrap();
        file
    }

    fn search(cwd: Option<&str>) -> Search {
        Search {
            cwd: cwd.map(str::to_owned),
            limit: 20,
            scan: 60,
        }
    }

    #[test]
    fn folders_are_named_as_claude_code_does() {
        assert_eq!(encode("/tmp/a b_c/é"), "-tmp-a-b-c--");
        let long = encode(&format!("/{}", "a".repeat(250)));
        assert_eq!((long.len(), &long[..3]), (207, "-aa"));
        assert_eq!(base36(35 * 36 + 1), "z1");
    }

    #[test]
    fn a_list_shows_the_users_words_and_the_given_name() {
        let test = TestFolder::new();
        let said = |text: &str| json!({ "type": "user", "sessionId": "one", "cwd": "/work", "message": { "content": text } });
        let command = "<command-message>review</command-message><command-name>/review</command-name>\
                       <command-args>12</command-args>";
        let mut own = said("not mine");
        own["isMeta"] = true.into();
        let records = [
            own,
            said("Fix\n the  bug"),
            json!({ "type": "ai-title", "aiTitle": "Bug fix" }),
            json!({ "type": "custom-title", "customTitle": " Mine " }),
            said("[Request interrupted by user]"),
            said(command),
        ];
        save(&test.0, "/work", "one", &records);
        save(&test.0, "/other", "two", &[json!({ "type": "summary" })]);
        let found = list(&test.0, &search(None)).unwrap();
        assert_eq!(found.len(), 1);
        let one = &found[0];
        assert_eq!((&*one.id, &*one.cwd), ("one", "/work"));
        assert_eq!(one.title.as_deref(), Some("Mine"));
        assert_eq!(one.first_prompt.as_deref(), Some("Fix the bug"));
        assert_eq!(one.last_prompt.as_deref(), Some("/review 12"));
        assert_eq!(list(&test.0, &search(Some("/other"))).unwrap(), []);
        assert_eq!(list(&test.0.join("none"), &search(None)).unwrap(), []);
    }

    #[test]
    fn a_conversation_is_found_after_its_folder_moved() {
        let test = TestFolder::new();
        let file = save(
            &test.0,
            "/before",
            "one",
            &[json!({ "type": "custom-title" })],
        );
        assert_eq!(find(&test.0, "/after", "one").unwrap(), Some(file.clone()));
        assert_eq!(find(&test.0, "/after", "two").unwrap(), None);
        let outside = format!("../{}/one", encode("/before"));
        assert_eq!(find(&test.0, "/after", &outside).unwrap(), None);
        assert_eq!(given_name(&file).unwrap(), None);
    }
}
