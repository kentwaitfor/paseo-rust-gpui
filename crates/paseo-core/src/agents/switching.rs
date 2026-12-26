//! An agent that goes on with another provider. It stays the same agent for the user, but the new
//! provider begins a conversation of its own.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{Agent, Config, Plan, Saved, Session};

/// The provider that an agent moves to, and what the user chose there. In the form that Paseo
/// saves and sends.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Target {
    pub provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "modeId", skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(rename = "thinkingOptionId", skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    #[serde(rename = "providerOptions", skip_serializing_if = "Option::is_none")]
    pub options: Option<Map<String, Value>>,
}

/// A conversation that an agent had with a provider before it moved to another one.
#[derive(Debug, Clone, PartialEq)]
pub struct Former {
    pub provider: String,
    pub saved: Saved,
}

impl Former {
    fn is(&self, other: &Self) -> bool {
        self.provider == other.provider
            && self.saved.id == other.saved.id
            && self.saved.native_handle == other.saved.native_handle
    }

    /// Whether the provider knows the conversation under this name.
    pub fn has_name(&self, provider: &str, name: &str) -> bool {
        self.provider == provider && (self.saved.id == name || self.native_name() == Some(name))
    }

    pub fn native_name(&self) -> Option<&str> {
        self.saved.native_handle.as_ref().and_then(Value::as_str)
    }
}

impl Agent {
    /// What the agent gets with another provider: the user's choice there, and what belongs to the
    /// agent itself.
    pub fn config_for(&self, target: &Target) -> Config {
        let some = |choice: &Option<String>| choice.clone().filter(|choice| !choice.is_empty());
        Config {
            model: some(&target.model),
            mode: some(&target.mode),
            thinking: some(&target.thinking),
            provider_options: target.options.clone(),
            instructions: self.config.instructions.clone(),
            tool_servers: self.config.tool_servers.clone(),
            tool_policy: self.config.tool_policy.clone(),
        }
    }

    /// The conversation that the agent has now. `None` if its provider could not go back to it.
    pub fn conversation(&self) -> Option<Former> {
        let session = &self.session;
        (!session.id.is_empty()).then(|| Former {
            provider: self.provider.clone(),
            saved: Saved {
                id: session.id.clone(),
                native_handle: session.native_handle.clone(),
                metadata: session.metadata.clone(),
            },
        })
    }

    /// Goes on with another provider, and remembers the conversation with the last one. What was
    /// measured or went wrong there no longer counts.
    pub fn move_over(&mut self, provider: String, config: Config, session: Session, now: &str) {
        let conversation = self.conversation();
        let plan = Plan {
            id: std::mem::take(&mut self.id),
            provider,
            cwd: std::mem::take(&mut self.cwd),
            workspace_id: self.workspace_id.take(),
            title: self.title.take(),
            passing_title: None,
            labels: std::mem::take(&mut self.labels),
            metadata: std::mem::take(&mut self.metadata),
            config,
            variables: std::mem::take(&mut self.variables),
            visibility: self.visibility,
        };
        let mut agent = Self::new(plan, session, &self.created_at);
        agent.updated_at = now.into();
        agent.last_user_message_at = self.last_user_message_at.take();
        agent.archived_at = self.archived_at.take();
        agent.awaited = self.awaited;
        agent.former = std::mem::take(&mut self.former);
        if let Some(last) = conversation
            && !agent.former.iter().any(|known| known.is(&last))
        {
            agent.former.push(last);
        }
        *self = agent;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Outcome, Status};
    use super::*;

    fn session(id: &str) -> Session {
        Session {
            id: id.into(),
            ..Session::default()
        }
    }

    #[test]
    fn an_agent_that_moves_stays_the_same_one_without_its_old_results() {
        let plan = Plan {
            id: "a".into(),
            provider: "p".into(),
            title: Some("t".into()),
            config: Config {
                model: Some("m".into()),
                instructions: Some("be brief".into()),
                ..Config::default()
            },
            variables: [("KEY".to_owned(), "secret".to_owned())]
                .into_iter()
                .collect(),
            ..Plan::default()
        };
        assert_eq!(format!("{:?}", plan.variables), r#"{"KEY"}"#);
        let mut agent = Agent::new(plan, session("1"), "0");
        agent.ready("1");
        agent.start("t".into(), "2").unwrap();
        agent.heard_user("2");
        let failed = Outcome::Failed {
            error: "e".into(),
            code: None,
            details: None,
        };
        agent.end("t", &failed, "3");
        let target = Target {
            provider: "q".into(),
            mode: Some("plan".into()),
            model: Some("".into()),
            ..Target::default()
        };
        let config = agent.config_for(&target);
        assert_eq!(config.model, None);
        assert_eq!(config.instructions.as_deref(), Some("be brief"));
        agent.move_over("q".into(), config, session("2"), "4");
        assert_eq!((&*agent.id, &*agent.provider), ("a", "q"));
        assert_eq!(agent.title.as_deref(), Some("t"));
        assert!(agent.variables.iter().eq([("KEY", "secret")]));
        assert_eq!((&*agent.created_at, &*agent.updated_at), ("0", "4"));
        assert_eq!(agent.last_user_message_at.as_deref(), Some("2"));
        assert_eq!(
            (agent.status(), agent.last_turn()),
            (Status::Initializing, None)
        );
        assert_eq!((&agent.last_error, agent.attention()), (&None, None));
        assert!(agent.former[0].has_name("p", "1") && !agent.former[0].has_name("q", "1"));

        // A conversation is only kept once.
        for (provider, id) in [("p", "1"), ("q", "2"), ("p", "3")] {
            agent.move_over(provider.into(), Config::default(), session(id), "5");
        }
        let kept: Vec<_> = agent.former.iter().map(|one| &*one.saved.id).collect();
        assert_eq!(kept, ["1", "2"]);
    }
}
