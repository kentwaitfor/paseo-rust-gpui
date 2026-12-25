//! The user's own prompts and skills, as files in Codex's folder and in the project.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use paseo_core::agents::{Command, CommandKind};

use crate::adapters::program::Launch;

/// What a message with one of the user's prompts begins with, after the slash.
const PREFIX: &str = "prompts:";
const ENDING: &str = ".md";

/// Where Codex keeps its settings and the user's prompts.
pub fn folder(launch: &Launch) -> Option<PathBuf> {
    let chosen = launch.variable("CODEX_HOME").map(PathBuf::from);
    chosen.or_else(|| Some(std::env::home_dir()?.join(".codex")))
}

/// A message that begins with a slash and a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Typed<'a> {
    pub name: &'a str,
    /// What follows the name. Empty if nothing does.
    pub arguments: &'a str,
}

impl<'a> Typed<'a> {
    /// `None` if the text is no command. `/tmp/build.log` is only a path.
    pub fn read(text: &'a str) -> Option<Self> {
        let rest = text.trim().strip_prefix('/')?;
        let (name, arguments) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let is_name = !name.is_empty() && !name.contains('/');
        is_name.then(|| Self {
            name,
            arguments: arguments.trim(),
        })
    }
}

/// The user's prompts as commands. Each one is a file.
pub fn list(folder: &Path) -> Vec<Command> {
    let entries = std::fs::read_dir(folder.join("prompts"));
    let entries = entries.into_iter().flatten().flatten();
    let files = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
    let prompts = files.filter_map(|entry| {
        let file = entry.file_name().into_string().ok()?;
        let name = file.strip_suffix(ENDING).filter(|name| !name.is_empty())?;
        let (mut about, _) = front_matter(&read(&entry.path())?);
        let hint = about.remove("argument-hint");
        let description = about.remove("description");
        Some(Command {
            name: format!("{PREFIX}{name}"),
            description: description.unwrap_or_else(|| "Custom prompt".into()),
            argument_hint: hint
                .or_else(|| about.remove("argument_hint"))
                .unwrap_or_default(),
            kind: Some(CommandKind::Command),
        })
    });
    prompts.collect()
}

/// The text of the user's prompt, if the message begins with one.
pub fn find(folder: &Path, typed: Typed) -> Option<std::io::Result<String>> {
    let name = typed.name.strip_prefix(PREFIX)?;
    let known = list(folder);
    known.iter().find(|prompt| prompt.name == typed.name)?;
    let file = folder.join("prompts").join(format!("{name}{ENDING}"));
    let text = std::fs::read(file).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    Some(text.map(|text| front_matter(&text).1))
}

/// The skills in the folders for an agent in `cwd`, for a Codex that cannot list them. The first
/// one with a name counts.
pub fn skills(folder: Option<&Path>, cwd: &Path) -> Vec<Command> {
    let mut places = vec![cwd];
    if let Some(repository) = cwd.ancestors().find(|above| above.join(".git").exists()) {
        places.extend(cwd.parent());
        places.push(repository);
    }
    let own = places.into_iter().map(|place| place.join(".codex"));
    let mut found: Vec<Command> = vec![];
    for place in own.chain(folder.map(Path::to_owned)) {
        let entries = std::fs::read_dir(place.join("skills"));
        for entry in entries.into_iter().flatten().flatten() {
            let kind = entry.file_type();
            if !kind.is_ok_and(|kind| kind.is_dir() || kind.is_symlink()) {
                continue;
            }
            let Some(text) = read(&entry.path().join("SKILL.md")) else {
                continue;
            };
            let (mut about, _) = front_matter(&text);
            if let (Some(name), Some(description)) =
                (about.remove("name"), about.remove("description"))
                && found.iter().all(|skill| skill.name != name)
            {
                found.push(skill(name, description));
            }
        }
    }
    found
}

pub fn skill(name: String, description: String) -> Command {
    Command {
        name,
        description,
        argument_hint: String::new(),
        kind: Some(CommandKind::Skill),
    }
}

fn read(file: &Path) -> Option<String> {
    let bytes = std::fs::read(file).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The settings at the top of a Markdown file, and the text after them. This reads only simple
/// lines, as Paseo does.
fn front_matter(text: &str) -> (HashMap<String, String>, String) {
    let whole = || (HashMap::new(), text.to_owned());
    let mut lines = text.split('\n');
    if lines.next().is_none_or(|first| first.trim() != "---") {
        return whole();
    }
    let lines: Vec<_> = lines.collect();
    let Some(end) = lines.iter().position(|line| line.trim() == "---") else {
        return whole();
    };
    let settings = lines[..end].iter().filter_map(|line| {
        let line = line.trim();
        let (key, value) = line.split_once(':').filter(|_| !line.starts_with('#'))?;
        let value = value.trim();
        let value = value.strip_prefix(['\'', '"']).unwrap_or(value);
        let value = value.strip_suffix(['\'', '"']).unwrap_or(value);
        let is_set = !key.is_empty() && !value.is_empty();
        is_set.then(|| (key.trim().to_owned(), value.to_owned()))
    });
    (settings.collect(), lines[end + 1..].join("\n"))
}

/// Puts the arguments into a prompt: `$1` to `$9`, `$ARGUMENTS` for all of them, and `$NAME` for
/// `NAME=value`. `$$` is a dollar sign.
pub fn fill(template: &str, arguments: &str) -> String {
    let (named, numbered) = split(arguments);
    let mut names: Vec<_> = named.keys().collect();
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let mut filled = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('$') {
        filled.push_str(before);
        rest = after;
        if let Some(after) = rest.strip_prefix('$') {
            filled.push('$');
            rest = after;
        } else if let Some(after) = rest.strip_prefix("ARGUMENTS") {
            filled.push_str(arguments);
            rest = after;
        } else if let Some(number @ '1'..='9') = rest.chars().next() {
            let place = number as usize - '1' as usize;
            filled.push_str(numbered.get(place).map_or("", String::as_str));
            rest = &rest[1..];
        } else if let Some(name) = names.iter().find(|name| begins_with(rest, name)) {
            filled.push_str(&named[*name]);
            rest = &rest[name.len()..];
        } else {
            filled.push('$');
        }
    }
    filled + rest
}

/// Whether the text begins with the name and the word ends there.
fn begins_with(text: &str, name: &str) -> bool {
    let is_word = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
    text.strip_prefix(name).is_some_and(|rest| {
        let last = name.chars().next_back().is_some_and(is_word);
        last != rest.chars().next().is_some_and(is_word)
    })
}

/// The arguments with a name, and the others in their order.
fn split(arguments: &str) -> (HashMap<String, String>, Vec<String>) {
    let mut named = HashMap::new();
    let mut numbered = vec![];
    for word in words(arguments) {
        match word.split_once('=') {
            Some((name, value)) if !name.is_empty() => {
                named.insert(name.to_owned(), value.to_owned());
            }
            _ => numbered.push(word),
        }
    }
    (named, numbered)
}

/// Splits the arguments at spaces, except in quotes.
fn words(arguments: &str) -> Vec<String> {
    let mut words = vec![];
    let mut word = String::new();
    let mut quote = None;
    let mut letters = arguments.chars().peekable();
    while let Some(letter) = letters.next() {
        match quote {
            Some(mark) if letter == mark => quote = None,
            Some(mark) => {
                let escaped = |next: &char| *next == mark || ['\\', 'n', 't'].contains(next);
                let next = letters.next_if(|next| letter == '\\' && escaped(next));
                word.push(match next {
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some(next) => next,
                    None => letter,
                });
            }
            None if ['\'', '"'].contains(&letter) => quote = Some(letter),
            None if letter.is_whitespace() => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            None => word.push(letter),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    fn write(folder: &Path, file: &str, text: &str) {
        let file = folder.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    #[test]
    fn a_command_is_a_slash_and_a_name() {
        let typed = Typed::read(" /goal  ship it \n").unwrap();
        assert_eq!((typed.name, typed.arguments), ("goal", "ship it"));
        assert_eq!(Typed::read("/compact").unwrap().arguments, "");
        for text in ["/", "goal", "/tmp/build.log", "/ goal", ""] {
            assert_eq!(Typed::read(text), None, "{text}");
        }
    }

    #[test]
    fn prompts_are_the_markdown_files_of_the_folder() {
        let home = TestFolder::new();
        let about = "---\n# note\ndescription: \"Review it\"\nargument_hint: '[file]'\n---\nLook";
        write(&home.0, "prompts/review.md", about);
        write(&home.0, "prompts/plain.md", "Just do it");
        write(&home.0, "prompts/notes.txt", "no prompt");
        write(&home.0, "prompts/.md", "no name");
        write(&home.0, "prompts/folder.md/inside.md", "no file");
        let mut prompts = list(&home.0);
        prompts.sort_by(|a, b| a.name.cmp(&b.name));
        let shown = prompts.iter().map(|prompt| {
            let Command {
                name,
                description,
                argument_hint,
                ..
            } = prompt;
            [&**name, description, argument_hint]
        });
        let shown: Vec<_> = shown.collect();
        let plain = ["prompts:plain", "Custom prompt", ""];
        assert_eq!(shown, [plain, ["prompts:review", "Review it", "[file]"]]);

        let text = |typed| find(&home.0, Typed::read(typed).unwrap()).map(Result::unwrap);
        assert_eq!(text("/prompts:review a.rs").as_deref(), Some("Look"));
        assert_eq!(text("/prompts:missing"), None);
        assert_eq!(text("/review"), None);
    }

    #[test]
    fn the_nearest_skill_with_a_name_counts() {
        let top = TestFolder::new();
        let (home, project) = (top.0.join("home"), top.0.join("project"));
        let skill =
            |name: &str, about: &str| format!("---\nname: {name}\ndescription: {about}\n---");
        write(&project, ".git/HEAD", "");
        write(
            &project,
            "deep/er/.codex/skills/a/SKILL.md",
            &skill("a", "near"),
        );
        write(
            &project,
            "deep/.codex/skills/b/SKILL.md",
            &skill("b", "above"),
        );
        write(&project, ".codex/skills/a/SKILL.md", &skill("a", "far"));
        write(&project, ".codex/skills/c/SKILL.md", "---\nname: c\n---");
        write(&home, "skills/d/SKILL.md", &skill("d", "own"));
        let found = skills(Some(&home), &project.join("deep/er"));
        let found = found
            .iter()
            .map(|skill| (&*skill.name, &*skill.description));
        let found: Vec<_> = found.collect();
        assert_eq!(found, [("a", "near"), ("b", "above"), ("d", "own")]);
    }

    #[test]
    fn arguments_take_the_places_of_their_names() {
        for (template, arguments, filled) in [
            (
                "$1 and $2, not $3.",
                "one 'two words'",
                "one and two words, not .",
            ),
            ("All: $ARGUMENTS", "a  b=c", "All: a  b=c"),
            ("$FILE $FILES $FILE_X", "FILE=a FILES=b", "a b $FILE_X"),
            ("costs $$1 or $x", "one", "costs $1 or $x"),
            ("$1", "'$2' other", "$2"),
            ("$10", "one", "one0"),
            ("$A", r#"A="x\n\"y\" \z""#, "x\n\"y\" \\z"),
            ("$1", "=x", "=x"),
            ("$ARGUMENTS|$1", "", "|"),
        ] {
            assert_eq!(fill(template, arguments), filled, "{template}");
        }
    }

    #[test]
    fn a_file_without_an_end_of_its_settings_is_all_text() {
        assert_eq!(front_matter("---\na: b").1, "---\na: b");
        assert_eq!(front_matter("text\n---\n").1, "text\n---\n");
        let (about, text) = front_matter("---\na: b: c\nempty:\n---\n\nbody\n");
        assert_eq!(about, HashMap::from([("a".into(), "b: c".into())]));
        assert_eq!(text, "\nbody\n");
    }
}
