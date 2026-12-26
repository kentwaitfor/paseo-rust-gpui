//! Commands that Codex runs beside its turns: `/compact` and `/goal`.

use serde_json::{Value, json};

use super::prompts::Typed;
use super::setup::Version;
use paseo_core::agents::{Command, CommandKind};

/// The first Codex with goals.
const GOALS_SINCE: Version = Version(0, 128, 0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aside {
    Compact,
    Goal(Goal),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    Set(String),
    Pause,
    Resume,
    Clear,
    /// The user only typed `/goal`.
    Missing,
}

pub fn has_goals(version: Option<Version>) -> bool {
    version.is_some_and(|version| version >= GOALS_SINCE)
}

impl Aside {
    pub fn read(text: &str, has_goals: bool) -> Option<Self> {
        let typed = Typed::read(text)?;
        match typed.name {
            "compact" => Some(Self::Compact),
            "goal" if has_goals => Some(Self::Goal(Goal::read(typed.arguments))),
            _ => None,
        }
    }

    pub fn commands(has_goals: bool) -> Vec<Command> {
        let command = |name: &str, description: &str, hint: &str| Command {
            name: name.into(),
            description: description.into(),
            argument_hint: hint.into(),
            kind: Some(CommandKind::Command),
        };
        let compact = "Summarize conversation to prevent hitting the context limit";
        let mut commands = vec![command("compact", compact, "")];
        if has_goals {
            let goal = "Set, pause, resume, or clear the agent's goal";
            commands.push(command("goal", goal, "[<objective>|pause|resume|clear]"));
        }
        commands
    }
}

impl Goal {
    fn read(arguments: &str) -> Self {
        match &*arguments.to_lowercase() {
            "" => Self::Missing,
            "pause" => Self::Pause,
            "resume" => Self::Resume,
            "clear" => Self::Clear,
            _ => Self::Set(arguments.into()),
        }
    }

    /// What Codex is asked for it. `None` if there is nothing to ask.
    pub fn request(&self, thread: &str) -> Option<(&'static str, Value)> {
        let set = "thread/goal/set";
        Some(match self {
            Self::Set(goal) => {
                let params = json!({ "threadId": thread, "objective": goal, "status": "active" });
                (set, params)
            }
            Self::Pause => (set, json!({ "threadId": thread, "status": "paused" })),
            Self::Resume => (set, json!({ "threadId": thread, "status": "active" })),
            Self::Clear => ("thread/goal/clear", json!({ "threadId": thread })),
            Self::Missing => return None,
        })
    }

    /// What the user reads when it is done.
    pub fn done(&self) -> String {
        match self {
            Self::Set(goal) => format!("Goal set: {goal}"),
            Self::Pause => "Goal paused.".into(),
            Self::Resume => "Goal resumed.".into(),
            Self::Clear => "Goal cleared.".into(),
            Self::Missing => "Usage: /goal <objective>|pause|resume|clear".into(),
        }
    }
}

/// The answer to such a command as a paragraph of its own.
pub fn paragraph(text: &str) -> String {
    format!("{}\n\n", text.trim_end_matches('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_goal_is_a_command_only_where_codex_has_goals() {
        assert!(!has_goals(None));
        assert!(!has_goals(Some(Version(0, 127, 9))));
        assert!(has_goals(Some(GOALS_SINCE)));
        assert_eq!(Aside::read("/goal x", false), None);
        assert_eq!(Aside::read("/compact now", false), Some(Aside::Compact));
        assert_eq!(Aside::read("/other", true), None);
        assert_eq!(Aside::commands(false).len(), 1);
        assert_eq!(Aside::commands(true).len(), 2);
    }

    #[test]
    fn only_a_single_word_is_an_order_about_the_goal() {
        for (text, goal) in [
            ("/goal", Goal::Missing),
            ("/goal PAUSE", Goal::Pause),
            ("/goal resume ", Goal::Resume),
            ("/goal clear", Goal::Clear),
            ("/goal clear the table", Goal::Set("clear the table".into())),
        ] {
            assert_eq!(Aside::read(text, true), Some(Aside::Goal(goal)), "{text}");
        }
    }
}
