//! Turns a message of the user into what OpenCode takes: a prompt, a command, or a request to make
//! the conversation shorter.

use std::ops::Range;

use paseo_core::agents::{Block, Command, CommandKind, Prompt, written};
use serde_json::{Value, json};

use super::catalog::COMPACT;
use crate::providers::ProviderError;

#[derive(Debug, Clone, PartialEq)]
pub enum Prepared {
    Compact,
    Command { name: String, content: Content },
    Prompt(Content),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Content {
    pub text: String,
    files: Vec<Value>,
    skills: Vec<Value>,
}

impl Content {
    /// Adds itself to the body of a request.
    pub fn add_to(&self, body: &mut Value) {
        body["text"] = self.text.as_str().into();
        if !self.files.is_empty() {
            body["files"] = self.files.clone().into();
        }
        if !self.skills.is_empty() {
            body["skills"] = self.skills.clone().into();
        }
    }
}

/// A part of the message. Commands and skills count only where the user typed them.
#[derive(Debug, Clone, PartialEq)]
struct Segment {
    text: String,
    typed: bool,
}

/// `load` lists the commands and skills. It takes a while, so it is only used if the message seems
/// to name one.
pub async fn prepare(
    prompt: &Prompt,
    load: impl AsyncFnOnce() -> Result<Vec<Command>, ProviderError>,
) -> Result<Prepared, ProviderError> {
    let mut files = vec![];
    let mut segments = vec![];
    for block in &prompt.blocks {
        let (text, typed) = match block {
            Block::Picture(picture) => {
                let uri = format!("data:{};base64,{}", picture.mime, picture.data);
                files.push(json!({ "uri": uri }));
                continue;
            }
            Block::Typed(text) => (text.clone(), true),
            Block::Attached(attached) => (written(attached), false),
        };
        segments.push(Segment { text, typed });
    }
    let typed = segments.iter().filter(|segment| segment.typed);
    let typed: Vec<_> = typed.map(|segment| segment.text.as_str()).collect();
    let typed = typed.join("\n");
    let leading = segments.first().is_some_and(|first| first.typed);
    let leading = leading.then(|| leading_name(typed.trim())).flatten();
    if leading.is_some_and(|name| COMPACT.contains(&name)) {
        return Ok(Prepared::Compact);
    }
    let plain = |segments: &[Segment]| Content {
        text: join(segments.iter().map(|segment| segment.text.as_str())),
        ..Content::default()
    };
    if leading.is_none() && !names_something(&segments) {
        let content = plain(&segments);
        return Ok(Prepared::Prompt(Content { files, ..content }));
    }

    let known = load().await?;
    let is_skill = |command: &&Command| command.kind == Some(CommandKind::Skill);
    let skills: Vec<_> = known.iter().filter(is_skill).collect();
    let skills: Vec<_> = skills.iter().map(|skill| skill.name.as_str()).collect();
    let command = leading.and_then(|name| known.iter().find(|command| command.name == name));
    if let Some(command) = command.filter(|command| !is_skill(command)) {
        let segments = without_command(segments, &command.name);
        let content = with_skills(&segments, &skills, false).unwrap_or_else(|| plain(&segments));
        return Ok(Prepared::Command {
            name: command.name.clone(),
            content: Content { files, ..content },
        });
    }
    let content = with_skills(&segments, &skills, true).unwrap_or_else(|| plain(&segments));
    Ok(Prepared::Prompt(Content { files, ..content }))
}

fn join<'a>(texts: impl Iterator<Item = &'a str>) -> String {
    texts.collect::<Vec<_>>().join("\n")
}

/// What stands after the slash that a message begins with.
fn leading_name(text: &str) -> Option<&str> {
    let name = text.strip_prefix('/')?;
    let name = name.split(char::is_whitespace).next()?;
    (!name.is_empty()).then_some(name)
}

fn without_command(segments: Vec<Segment>, command: &str) -> Vec<Segment> {
    let mut found = false;
    let kept = segments.into_iter().filter_map(|mut segment| {
        if segment.typed && !found {
            let text = segment.text.trim_start();
            if text.is_empty() {
                return None;
            }
            found = true;
            let rest = text.strip_prefix('/');
            let rest = rest.and_then(|rest| rest.strip_prefix(command));
            if let Some(rest) = rest {
                segment.text = rest.trim_start().into();
            }
        }
        (!segment.text.is_empty()).then_some(segment)
    });
    kept.collect()
}

/// Whether a word that the user typed could be the name of a skill.
fn names_something(segments: &[Segment]) -> bool {
    let typed = segments.iter().filter(|segment| segment.typed);
    let mut typed = typed.map(|segment| segment.text.as_str());
    typed.any(|text| {
        let pieces = pieces(text);
        let mut words = pieces.iter().flat_map(|piece| piece.slash_words(text));
        words.any(|word| {
            let name = &text[word][1..];
            !name.contains('/') && !without_punctuation(name).is_empty()
        })
    })
}

fn without_punctuation(name: &str) -> &str {
    name.trim_end_matches(['.', ',', '!', '?', ';', ':', ')', ']', '}'])
}

/// A stretch of a text that is all code, or none of it.
struct Piece {
    at: Range<usize>,
    is_code: bool,
}

impl Piece {
    /// The words that begin with a slash and go on, unless this is code.
    fn slash_words(&self, text: &str) -> Vec<Range<usize>> {
        if self.is_code {
            return vec![];
        }
        let mut words = vec![];
        let mut start = None;
        let part = &text[self.at.clone()];
        let ends = std::iter::once((part.len(), ' '));
        for (at, letter) in part.char_indices().chain(ends) {
            let at = self.at.start + at;
            if !letter.is_whitespace() {
                start.get_or_insert(at);
            } else if let Some(start) = start.take() {
                words.push(start..at);
            }
        }
        // Right after code there is no new word.
        let begins = |at: usize| {
            text[..at]
                .chars()
                .next_back()
                .is_none_or(char::is_whitespace)
        };
        words.retain(|word| {
            let is_new = word.start > self.at.start || begins(word.start);
            is_new && word.len() > 1 && text[word.clone()].starts_with('/')
        });
        words
    }
}

fn pieces(text: &str) -> Vec<Piece> {
    let mut pieces = vec![];
    let mut prose = 0;
    let mut at = 0;
    let mut code = |prose: &mut usize, start: usize, end: usize| {
        if start > *prose {
            let at = *prose..start;
            pieces.push(Piece { at, is_code: false });
        }
        if end > start {
            let at = start..end;
            pieces.push(Piece { at, is_code: true });
        }
        *prose = end;
    };
    let bytes = text.as_bytes();
    while at < text.len() {
        let line_starts = at == 0 || bytes[at - 1] == b'\n';
        if line_starts && let Some(end) = fence_end(text, at) {
            code(&mut prose, at, end);
            at = end;
        } else if bytes[at] == b'`' {
            let run = run_length(&bytes[at..], b'`');
            if let Some(end) = inline_end(bytes, at + run, run) {
                code(&mut prose, at, end);
                at = end;
            } else {
                at += run;
            }
        } else {
            at += 1;
        }
    }
    code(&mut prose, text.len(), text.len());
    pieces
}

fn run_length(bytes: &[u8], letter: u8) -> usize {
    bytes.iter().take_while(|byte| **byte == letter).count()
}

/// The letter of a fence, its length, and what stands after it.
fn fence(line: &str) -> Option<(u8, usize, &str)> {
    let inner = line.trim_start_matches(' ');
    let letter = *inner.as_bytes().first()?;
    let length = run_length(inner.as_bytes(), letter);
    let is_fence = matches!(letter, b'`' | b'~') && length >= 3 && line.len() - inner.len() <= 3;
    is_fence.then(|| (letter, length, &inner[length..]))
}

/// Where the block of code ends that begins with the line at `start`.
fn fence_end(text: &str, start: usize) -> Option<usize> {
    let mut lines = text[start..].split_inclusive('\n');
    let first = lines.next()?;
    let (letter, length, name) = fence(first)?;
    if letter == b'`' && name.contains('`') {
        return None;
    }
    let mut end = start + first.len();
    for line in lines {
        end += line.len();
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let closes = fence(line).is_some_and(|(own, count, rest)| {
            own == letter && count >= length && rest.trim_matches([' ', '\t']).is_empty()
        });
        if closes {
            break;
        }
    }
    Some(end)
}

/// Where the code ends that began with so many ticks.
fn inline_end(bytes: &[u8], mut at: usize, ticks: usize) -> Option<usize> {
    while at < bytes.len() {
        let run = run_length(&bytes[at..], b'`');
        if run == ticks {
            return Some(at + run);
        }
        at += run.max(1);
    }
    None
}

/// A skill's name in the rewritten text, counted in UTF-16.
struct Mention {
    id: String,
    at: Range<usize>,
}

/// Writes the skills as OpenCode does. `None` if the message names none.
fn with_skills(segments: &[Segment], skills: &[&str], alone: bool) -> Option<Content> {
    let mut texts = vec![];
    let mut mentions: Vec<Mention> = vec![];
    let mut more = false;
    let mut offset = 0;
    for segment in segments {
        let text = if segment.typed {
            let (text, found, others) = rewrite(&segment.text, skills);
            more |= others;
            mentions.extend(found.into_iter().map(|mention| Mention {
                at: offset + mention.at.start..offset + mention.at.end,
                ..mention
            }));
            text
        } else {
            segment.text.clone()
        };
        offset += letters(&text) + 1;
        texts.push(text);
    }
    let mut known = std::collections::HashSet::new();
    mentions.retain(|mention| known.insert(mention.id.clone()));
    if mentions.is_empty() {
        return None;
    }
    if more || !alone {
        let skills = mentions.iter().map(|mention| {
            let Range { start, end } = mention.at;
            let text = format!("@{}", mention.id);
            json!({ "id": mention.id, "mention": { "start": start, "end": end, "text": text } })
        });
        return Some(Content {
            text: texts.join("\n"),
            skills: skills.collect(),
            files: vec![],
        });
    }
    // A message without any words of its own would tell the model nothing.
    let ids: Vec<_> = mentions.iter().map(|mention| mention.id.as_str()).collect();
    let plural = if ids.len() == 1 { "" } else { "s" };
    let mut request = Some(format!("Use the {} skill{plural}.", ids.join(", ")));
    let texts = segments.iter().filter_map(|segment| match segment.typed {
        true => request.take(),
        false => Some(segment.text.clone()),
    });
    Some(Content {
        text: texts.collect::<Vec<_>>().join("\n"),
        skills: ids.iter().map(|id| json!({ "id": id })).collect(),
        files: vec![],
    })
}

fn letters(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The text with `@skill` for `/skill`, the skills in it, and whether it says anything else.
fn rewrite(text: &str, skills: &[&str]) -> (String, Vec<Mention>, bool) {
    let mut rewritten = String::new();
    let mut mentions = vec![];
    let mut more = false;
    let mut done = 0;
    for piece in pieces(text) {
        more |= piece.is_code;
        for word in piece.slash_words(text) {
            let name = &text[word.start + 1..word.end];
            let stripped = without_punctuation(name);
            let known = [name, stripped];
            let known = known.into_iter().find(|name| skills.contains(name));
            let Some(id) = known.filter(|_| !name.contains('/')) else {
                continue;
            };
            let before = &text[done..word.start];
            rewritten.push_str(before);
            more |= !before.trim().is_empty();
            let start = letters(&rewritten);
            rewritten.push('@');
            rewritten.push_str(id);
            mentions.push(Mention {
                id: id.into(),
                at: start..letters(&rewritten),
            });
            done = word.start + 1 + id.len();
        }
    }
    let rest = &text[done..];
    more |= !rest.trim().is_empty();
    rewritten.push_str(rest);
    (rewritten, mentions, more)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str, kind: CommandKind) -> Command {
        Command {
            name: name.into(),
            description: String::new(),
            argument_hint: String::new(),
            kind: Some(kind),
        }
    }

    async fn prepared(blocks: Vec<Block>) -> Prepared {
        let prompt = Prompt {
            blocks,
            ..Prompt::from("")
        };
        let all = vec![
            known("compact", CommandKind::Command),
            known("shout", CommandKind::Command),
            known("greet", CommandKind::Skill),
            known("wave", CommandKind::Skill),
        ];
        prepare(&prompt, async || Ok(all)).await.unwrap()
    }

    async fn typed(text: &str) -> Prepared {
        prepared(vec![Block::Typed(text.into())]).await
    }

    /// The text and the skills of a prompt.
    async fn prompt(text: &str) -> (String, Value) {
        match typed(text).await {
            Prepared::Prompt(content) => (content.text, content.skills.into()),
            other => panic!("not a prompt: {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_plain_message_needs_no_list_of_commands() {
        let never = async || Err(ProviderError("asked".into()));
        for text in [
            "Hi",
            "see /docs/api.md",
            "`/greet`",
            "```\n/greet\n```\n",
            "a / b",
        ] {
            let found = prepare(&Prompt::from(text), never).await.unwrap();
            assert!(matches!(found, Prepared::Prompt(content) if content.text == text));
        }
        assert!(prepare(&Prompt::from("and /greet"), never).await.is_err());
    }

    #[tokio::test]
    async fn a_leading_command_loses_its_name() {
        assert_eq!(typed(" /compact now").await, Prepared::Compact);
        assert_eq!(typed("/summarize").await, Prepared::Compact);
        let command = typed("/shout  hello\nthere").await;
        let Prepared::Command { name, content } = command else {
            panic!("not a command");
        };
        assert_eq!((name.as_str(), &*content.text), ("shout", "hello\nthere"));
        let unknown = prompt("/other hello").await;
        assert_eq!(unknown, ("/other hello".into(), json!([])));
    }

    #[tokio::test]
    async fn a_command_after_an_attachment_is_text() {
        let attached = json!({ "type": "text", "text": "notes" });
        let blocks = vec![Block::Attached(attached), Block::Typed("/compact".into())];
        assert!(matches!(prepared(blocks).await, Prepared::Prompt(_)));
    }

    #[tokio::test]
    async fn skills_become_mentions_with_offsets_as_in_javascript() {
        let (text, skills) = prompt("😀 use /greet, then /greet and /wave.").await;
        assert_eq!(text, "😀 use @greet, then @greet and @wave.");
        let expected = json!([
            { "id": "greet", "mention": { "start": 7, "end": 13, "text": "@greet" } },
            { "id": "wave", "mention": { "start": 31, "end": 36, "text": "@wave" } },
        ]);
        assert_eq!(skills, expected);
    }

    #[tokio::test]
    async fn a_message_of_only_skills_gets_words() {
        let one = prompt("/greet").await;
        assert_eq!(
            one,
            ("Use the greet skill.".into(), json!([{ "id": "greet" }]))
        );
        let (two, _) = prompt("/greet /wave").await;
        assert_eq!(two, "Use the greet, wave skills.");
        let (code, _) = prompt("/greet `x`/wave").await;
        assert_eq!(code, "@greet `x`/wave");
    }

    #[tokio::test]
    async fn a_command_can_name_skills_too() {
        let Prepared::Command { content, .. } = typed("/shout /greet").await else {
            panic!("not a command");
        };
        let mut body = json!({});
        content.add_to(&mut body);
        let mention = json!({ "start": 0, "end": 6, "text": "@greet" });
        let skills = json!([{ "id": "greet", "mention": mention }]);
        assert_eq!(body, json!({ "text": "@greet", "skills": skills }));
    }

    #[test]
    fn code_ends_where_its_fence_does() {
        let text = "a\n~~~ x\n/greet\n``` \n~~~~\nb ``c ` d`` e";
        let found = pieces(text);
        let found: Vec<_> = found
            .iter()
            .map(|piece| (&text[piece.at.clone()], piece.is_code))
            .collect();
        let expected = [
            ("a\n", false),
            ("~~~ x\n/greet\n``` \n~~~~\n", true),
            ("b ", false),
            ("``c ` d``", true),
            (" e", false),
        ];
        assert_eq!(found, expected);
    }
}
