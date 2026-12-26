//! The command with which somebody goes on with an agent's chat in a terminal, without Paseo.

use paseo_protocol::{AgentSnapshotPayload, MutableDaemonConfigProvidersValue};
use serde_json::Value;

/// What the user has set for each provider.
pub type Settings = indexmap::IndexMap<String, MutableDaemonConfigProvidersValue>;

/// Why there is no such command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoCommand {
    /// The provider did not name its session yet.
    NoSession,
    /// Nobody knows how this provider goes on with one.
    UnknownProvider,
}

impl NoCommand {
    pub const fn text(self) -> &'static str {
        match self {
            Self::NoSession => "Resume ID not available",
            Self::UnknownProvider => "Resume command not available",
        }
    }
}

pub fn of_agent(agent: &AgentSnapshotPayload, settings: &Settings) -> Result<String, NoCommand> {
    let runs = agent.runtime_info.as_ref();
    let runs = runs.and_then(|runs| runs.session_id.as_ref());
    let kept = || Some(&agent.persistence.as_ref()?.as_ref()?.session_id);
    let session = runs.or_else(kept).filter(|session| !session.is_empty());
    let session = session.ok_or(NoCommand::NoSession)?;
    command(&agent.provider, session, settings).ok_or(NoCommand::UnknownProvider)
}

/// A provider that is made from another one goes on like that one, but with its own variables. Without these, the program
/// may look for the session in another folder.
pub fn command(provider: &str, session: &str, settings: &Settings) -> Option<String> {
    let mut chain: Vec<&str> = vec![];
    let mut next = Some(provider);
    let start = loop {
        let current = next.filter(|own| !own.is_empty() && !chain.contains(own))?;
        chain.push(current);
        if let Some(start) = start(current) {
            break start;
        }
        next = settings.get(current)?.extra.get("extends")?.as_str();
    };
    let mut variables = indexmap::IndexMap::new();
    for own in chain.iter().rev().filter_map(|own| settings.get(*own)) {
        let own = own.extra.get("env").and_then(Value::as_object);
        let own = own.into_iter().flatten().filter(|(name, _)| is_name(name));
        variables.extend(own.filter_map(|(name, value)| Some((name, value.as_str()?))));
    }
    let mut words: Vec<_> = variables
        .iter()
        .map(|(name, value)| format!("{name}={}", quoted(value)))
        .collect();
    words.push(format!("{start} {session}"));
    Some(words.join(" "))
}

fn start(provider: &str) -> Option<&'static str> {
    Some(match provider {
        "codex" => "codex resume",
        "claude" => "claude --resume",
        "hermes" => "hermes --resume",
        "pi" => "pi --session",
        "omp" => "omp --session",
        "opencode" => "opencode --session",
        _ => return None,
    })
}

fn is_name(name: &str) -> bool {
    let mut letters = name.chars();
    letters
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && letters.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// For a shell.
fn quoted(value: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "_./:=@%+-".contains(c);
    if !value.is_empty() && value.chars().all(is_plain) {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Story {
        provider: String,
        session: String,
        settings: Settings,
        command: Option<String>,
    }

    #[test]
    fn goes_on_as_the_original_does() {
        for line in include_str!("../tests/original-resume.jsonl").lines() {
            let story: Story = serde_json::from_str(line).expect("a story");
            let own = command(&story.provider, &story.session, &story.settings);
            assert_eq!(own, story.command, "{line}");
        }
    }

    #[test]
    fn the_session_that_runs_counts_first() {
        let agent = |runs: Value, kept: Value| {
            serde_json::from_value::<AgentSnapshotPayload>(serde_json::json!({
                "id": "a", "provider": "codex", "cwd": "/w", "model": null, "createdAt": "", "updatedAt": "",
                "lastUserMessageAt": null, "status": "idle", "title": null, "labels": {},
                "capabilities": {
                    "supportsStreaming": true, "supportsSessionPersistence": true, "supportsDynamicModes": true,
                    "supportsMcpServers": true, "supportsReasoningStream": true, "supportsToolInvocations": true,
                },
                "currentModeId": null, "availableModes": [], "pendingPermissions": [], "persistence": kept,
                "runtimeInfo": { "provider": "codex", "sessionId": runs },
            }))
            .expect("an agent")
        };
        let kept = serde_json::json!({ "provider": "codex", "sessionId": "kept" });
        let none = Settings::default();
        let command = |runs: Value, kept: Value| of_agent(&agent(runs, kept), &none);
        assert_eq!(
            command("runs".into(), kept.clone()),
            Ok("codex resume runs".into())
        );
        assert_eq!(command(Value::Null, kept), Ok("codex resume kept".into()));
        assert_eq!(command(Value::Null, Value::Null), Err(NoCommand::NoSession));
    }
}
