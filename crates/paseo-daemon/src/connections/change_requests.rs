//! Answers to requests that change how an agent works.

use paseo_core::agents::Change;
use paseo_protocol::{
    AgentConfigApply, AgentConfigApplyRequestMessage, AgentConfigApplyResponseMessage,
    SessionOutboundMessage as Answer, SetAgentFeatureRequestMessage,
    SetAgentFeatureResponseMessage, SetAgentModeRequestMessage, SetAgentModeResponseMessage,
    SetAgentModeResponseMessagePayload as Payload, SetAgentModelRequestMessage,
    SetAgentModelResponseMessage, SetAgentThinkingRequestMessage, SetAgentThinkingResponseMessage,
};
use serde_json::{Map, Value, json};

use super::Daemon;
use super::describe_agent::same_form;
use super::outbox::Outbox;
use crate::agents::AgentError;

type Notice = Option<&'static str>;

/// Which agent to change, for which request.
struct Target {
    request: String,
    agent: String,
    /// The provider that the client had in mind.
    provider: Option<String>,
}

impl Target {
    /// Makes the changes in their order. The first that fails ends it, and those before it stay.
    /// Returns the first notice.
    async fn change(&self, daemon: &Daemon, changes: Vec<Change>) -> Result<Notice, AgentError> {
        let mut first = None;
        for change in changes {
            let expected = self.provider.as_deref().filter(|name| !name.is_empty());
            let notice = daemon.agents.change(&self.agent, change, expected).await?;
            first = first.or(notice);
        }
        Ok(first)
    }

    /// `notice` is `None` for a request that never has one.
    async fn answer(
        self,
        outbox: &Outbox,
        failure: &str,
        made: Result<Option<Notice>, AgentError>,
        answer: impl FnOnce(Payload) -> Answer,
    ) -> Answer {
        let error = made.as_ref().err().map(ToString::to_string);
        let notice = |notice: Notice| {
            notice.and_then(|text| same_form(&json!({ "type": "warning", "message": text })).ok())
        };
        if let Some(error) = &error {
            outbox.log(&format!("Failed to {failure}: {error}")).await;
        }
        let payload = Payload {
            request_id: self.request,
            agent_id: self.agent,
            accepted: made.is_ok(),
            error,
            notice: made.ok().flatten().map(notice),
        };
        answer(payload)
    }
}

pub async fn mode(daemon: &Daemon, request: SetAgentModeRequestMessage, outbox: &Outbox) -> Answer {
    let target = Target {
        request: request.request_id,
        agent: request.agent_id,
        provider: request.expected_provider,
    };
    let change = Change::Mode(request.mode_id);
    let made = target.change(daemon, vec![change]).await.map(Some);
    target
        .answer(outbox, "set agent mode", made, |payload| {
            Answer::SetAgentModeResponse(Box::new(SetAgentModeResponseMessage {
                r#type: Default::default(),
                payload,
            }))
        })
        .await
}

pub async fn model(
    daemon: &Daemon,
    request: SetAgentModelRequestMessage,
    outbox: &Outbox,
) -> Answer {
    let target = Target {
        request: request.request_id,
        agent: request.agent_id,
        provider: request.expected_provider,
    };
    let change = Change::Model(chosen(request.model_id));
    let made = target.change(daemon, vec![change]).await.map(|_| None);
    target
        .answer(outbox, "set agent model", made, |payload| {
            Answer::SetAgentModelResponse(Box::new(SetAgentModelResponseMessage {
                r#type: Default::default(),
                payload,
            }))
        })
        .await
}

pub async fn thinking(
    daemon: &Daemon,
    request: SetAgentThinkingRequestMessage,
    outbox: &Outbox,
) -> Answer {
    let target = Target {
        request: request.request_id,
        agent: request.agent_id,
        provider: request.expected_provider,
    };
    let change = Change::Thinking(chosen(request.thinking_option_id));
    let made = target.change(daemon, vec![change]).await.map(Some);
    target
        .answer(outbox, "set agent thinking option", made, |payload| {
            Answer::SetAgentThinkingResponse(Box::new(SetAgentThinkingResponseMessage {
                r#type: Default::default(),
                payload,
            }))
        })
        .await
}

/// One of the provider's options, which older clients call features.
pub async fn feature(
    daemon: &Daemon,
    request: SetAgentFeatureRequestMessage,
    outbox: &Outbox,
) -> Answer {
    let target = Target {
        request: request.request_id,
        agent: request.agent_id,
        provider: request.expected_provider,
    };
    let change = Change::Options(Map::from_iter([(request.feature_id, request.value)]));
    let made = target.change(daemon, vec![change]).await.map(|_| None);
    target
        .answer(outbox, "set agent feature", made, |payload| {
            Answer::SetAgentFeatureResponse(Box::new(SetAgentFeatureResponseMessage {
                r#type: Default::default(),
                payload,
            }))
        })
        .await
}

/// Several changes at once.
pub async fn all(
    daemon: &Daemon,
    request: AgentConfigApplyRequestMessage,
    outbox: &Outbox,
) -> Answer {
    let target = Target {
        request: request.request_id,
        agent: request.agent_id,
        provider: request.expected_provider,
    };
    let made = match daemon.agents.get(&target.agent).await {
        Ok(agent) if agent.archived_at.is_some() => Err(AgentError::Archived(agent.id)),
        Ok(_) => target
            .change(daemon, changes(request.config))
            .await
            .map(Some),
        Err(error) => Err(error),
    };
    target
        .answer(outbox, "apply agent config", made, |payload| {
            Answer::AgentConfigApplyResponse(Box::new(AgentConfigApplyResponseMessage {
                r#type: Default::default(),
                payload,
            }))
        })
        .await
}

/// The model comes first, because the others depend on it, and the options last.
fn changes(config: AgentConfigApply) -> Vec<Change> {
    let mut options: Map<String, Value> = Map::new();
    for more in [config.feature_values, config.options] {
        options.extend(more.unwrap_or_default());
    }
    let model = config.model_id.map(|model| Change::Model(chosen(model)));
    let mode = config.mode_id.map(Change::Mode);
    let thinking = config.thinking_option_id;
    let thinking = thinking.map(|thinking| Change::Thinking(chosen(thinking)));
    let options = (!options.is_empty()).then_some(Change::Options(options));
    [model, mode, thinking, options]
        .into_iter()
        .flatten()
        .collect()
}

/// A blank choice is none.
fn chosen(choice: Option<String>) -> Option<String> {
    let choice = choice.map(|choice| choice.trim().to_owned());
    choice.filter(|choice| !choice.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_come_in_the_order_that_they_depend_on_each_other() {
        let config = json!({
            "options": { "a": 2 }, "featureValues": { "a": 1, "b": 1 }, "thinkingOptionId": " ",
            "modeId": "plan", "modelId": "m",
        });
        let changes = changes(serde_json::from_value(config).unwrap());
        let options = Map::from_iter([("a".into(), 2.into()), ("b".into(), 1.into())]);
        let want = [
            Change::Model(Some("m".into())),
            Change::Mode("plan".into()),
            Change::Thinking(None),
            Change::Options(options),
        ];
        assert_eq!(changes, want);
    }
}
