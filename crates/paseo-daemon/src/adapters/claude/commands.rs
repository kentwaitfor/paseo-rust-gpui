//! The commands and skills that a user can begin a message with.

use paseo_core::agents::{Command, CommandKind};
use serde_json::Value;

/// These only work at the start of a message. Claude Code does not say which of its entries are
/// skills, so everything else counts as one.
const COMMANDS: [&str; 10] = [
    "clear",
    "compact",
    "context",
    "debug",
    "extra-usage",
    "heapdump",
    "init",
    "loop",
    "schedule",
    "usage",
];

/// The apps have this one themselves.
const REWIND: &str = "rewind";

/// Reads the SDK's list.
pub fn commands(list: &Value) -> Vec<Command> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut commands: Vec<Command> = vec![];
    for command in list.as_array().into_iter().flatten() {
        let name = text(&command["name"]);
        let known = commands.iter().any(|known| known.name == name);
        if name.is_empty() || name.starts_with("__") || known {
            continue;
        }
        commands.push(Command {
            kind: Some(kind(&name)),
            name,
            description: text(&command["description"]),
            argument_hint: text(&command["argumentHint"]),
        });
    }
    if commands.iter().all(|command| command.name != REWIND) {
        commands.push(Command {
            name: REWIND.into(),
            description: "Rewind tracked files to a previous user message".into(),
            argument_hint: "[user_message_uuid]".into(),
            kind: None,
        });
    }
    commands.sort_by_cached_key(|command| place(&command.name));
    commands
}

fn kind(name: &str) -> CommandKind {
    if COMMANDS.contains(&name) {
        CommandKind::Command
    } else {
        CommandKind::Skill
    }
}

/// Sorts as people expect: signs, then digits, then letters, whatever their case.
fn place(name: &str) -> (Vec<(u8, char)>, Vec<bool>) {
    let class = |c: char| match c {
        '_' => 0,
        '-' => 1,
        c if !c.is_alphanumeric() => 2,
        c if c.is_numeric() => 3,
        _ => 4,
    };
    let letters = name.chars().flat_map(char::to_lowercase);
    let letters = letters.map(|c| (class(c), c)).collect();
    (letters, name.chars().map(char::is_uppercase).collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_list_is_sorted_and_has_each_name_once() {
        let list = json!([
            { "name": "review", "description": "Reviews", "argumentHint": "[pr]" },
            { "name": "review", "description": "Again", "argumentHint": "" },
            { "name": "__own", "description": "", "argumentHint": "" },
            { "name": "re-do", "description": "", "argumentHint": "" },
            { "name": "Compact", "description": "", "argumentHint": "" },
            { "name": "compact", "description": "", "argumentHint": "" },
        ]);
        let commands = commands(&list);
        let short: Vec<_> = commands.iter().map(|c| (&*c.name, c.kind)).collect();
        let (command, skill) = (Some(CommandKind::Command), Some(CommandKind::Skill));
        let want = [
            ("compact", command),
            ("Compact", skill),
            ("re-do", skill),
            ("review", skill),
            ("rewind", None),
        ];
        assert_eq!(short, want);
        assert_eq!(commands[3].description, "Reviews");
    }
}
