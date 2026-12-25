//! The messages that wait for an agent, as people see them.

use std::collections::BTreeSet;

use paseo_client::chat::{Content, Rows};
use paseo_client::synced::{AgentQueue, Shown, Status};
use paseo_protocol::{
    QueuedAgentMessagePayload, QueuedAgentMessagePayloadState, QueuedMessageSender,
    QueuedMessageSenderAgentNotificationEvent as Event,
};

/// In the order in which the agent gets them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Queue {
    pub waiting: Vec<Waiting>,
    /// They only go on after the next message of the user.
    pub is_paused: bool,
    pub has_failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub id: String,
    /// Who or what sent it. `None` for the user.
    pub sender: Option<(Cause, String)>,
    pub text: String,
    /// Such as "2 attachments".
    pub attachments: Option<String>,
    /// Such as "Switches to Codex".
    pub switch: Option<String>,
    pub can_edit: bool,
    /// Something is done with it already.
    pub is_busy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    Agent,
    ChangeRequest,
}

/// What others are called.
pub trait Names {
    fn agent(&self, id: &str) -> Option<&str>;
    fn provider<'a>(&'a self, id: &'a str) -> &'a str;
}

/// The IDs under which a message can be in the chat and in the queue.
pub fn in_chat(rows: &Rows) -> BTreeSet<&str> {
    let rows = rows.settled.iter().chain(&rows.live);
    let prompts = rows.filter_map(|row| match &row.content {
        Content::Prompt(prompt) => Some([&prompt.client_id, &prompt.message_id]),
        _ => None,
    });
    prompts.flatten().filter_map(Option::as_deref).collect()
}

/// `in_chat` has the messages that the chat shows already. They only go from here a little later.
pub fn present(shown: &Shown<AgentQueue>, in_chat: &BTreeSet<&str>, names: &dyn Names) -> Queue {
    let is_leaving = |item: &QueuedAgentMessagePayload| {
        item.state == QueuedAgentMessagePayloadState::Dispatching && in_chat.contains(&*item.id)
    };
    let list = shown.list.as_deref();
    let items = list.map_or(&[][..], |list| list.items());
    let staying: Vec<_> = items.iter().filter(|item| !is_leaving(item)).collect();
    Queue {
        is_paused: list.is_some_and(|list| list.about().held)
            && !staying.is_empty()
            && staying.len() == items.len(),
        has_failed: shown.status == Status::Failed,
        waiting: staying
            .into_iter()
            .map(|item| waiting(item, shown.pending.contains(&item.id), names))
            .collect(),
    }
}

fn waiting(item: &QueuedAgentMessagePayload, is_pending: bool, names: &dyn Names) -> Waiting {
    let (sender, text) = sender(item, names);
    let attachments = item.attachments.as_ref().map_or(0, Vec::len);
    let switch = item.provider_switch.as_ref();
    Waiting {
        id: item.id.clone(),
        // The box can't show attachments yet, and would lose them.
        can_edit: sender.is_none() && attachments == 0,
        sender,
        text,
        attachments: match attachments {
            0 => None,
            1 => Some("1 attachment".into()),
            more => Some(format!("{more} attachments")),
        },
        switch: switch.map(|to| format!("Switches to {}", names.provider(&to.provider))),
        is_busy: is_pending || item.state == QueuedAgentMessagePayloadState::Dispatching,
    }
}

fn sender(
    item: &QueuedAgentMessagePayload,
    names: &dyn Names,
) -> (Option<(Cause, String)>, String) {
    // What is written for agents starts with empty lines and markup. In one line, more of it says
    // something.
    let in_a_line = || item.text.split_whitespace().collect::<Vec<_>>().join(" ");
    let named = |id: &str, title: &Option<String>| {
        let own = title.as_deref().filter(|title| !title.is_empty());
        let known = names.agent(id).filter(|title| !title.is_empty());
        known.or(own).unwrap_or(id).to_owned()
    };
    match &item.sender {
        QueuedMessageSender::User(_) => (None, item.text.clone()),
        QueuedMessageSender::ChangeRequestUpdate(update) => {
            let is_gitlab = update.url.contains("/merge_requests/");
            let label = if is_gitlab { "MR update" } else { "PR update" };
            let sender = (Cause::ChangeRequest, label.to_owned());
            (Some(sender), update.url.clone())
        }
        QueuedMessageSender::AgentMessage(agent) => {
            let title = named(&agent.agent_id, &agent.title);
            let sender = (Cause::Agent, format!("Sent by {title}"));
            (Some(sender), in_a_line())
        }
        QueuedMessageSender::AgentNotification(agent) => {
            let what = match agent.event {
                Event::Finished => "finished",
                Event::Errored => "errored",
                Event::PermissionRequired => "needs permission",
                Event::Closed => "closed",
            };
            let title = named(&agent.agent_id, &agent.title);
            (Some((Cause::Agent, format!("{title} {what}"))), in_a_line())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use paseo_client::synced::Collection;
    use serde_json::{Value, json};

    use super::*;

    struct Known;

    impl Names for Known {
        fn agent(&self, id: &str) -> Option<&str> {
            (id == "known").then_some("Fix it")
        }

        fn provider<'a>(&'a self, _: &'a str) -> &'a str {
            "Codex"
        }
    }

    fn item(id: &str, sender: &Value, more: &Value) -> QueuedAgentMessagePayload {
        let mut item = json!({
            "id": id, "seq": 1, "enqueuedAt": "2026-01-01T00:00:00.000Z",
            "text": "\n\n<b>\n text", "sender": sender, "held": false, "state": "queued",
        });
        let fields = item.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        serde_json::from_value(item).unwrap()
    }

    fn shown(items: Vec<QueuedAgentMessagePayload>, is_held: bool) -> Shown<AgentQueue> {
        let about = serde_json::from_value(json!({ "held": is_held })).unwrap();
        let list = Collection::empty(about).with(|own, _| *own = items);
        Shown {
            status: Status::Ready,
            list: Some(Arc::new(list)),
            ..Shown::default()
        }
    }

    fn user() -> Value {
        json!({ "kind": "user" })
    }

    #[test]
    fn it_says_who_sent_a_message() {
        let agent = |id: &str| json!({ "kind": "agent_message", "agentId": id, "title": "Own" });
        let event = json!({
            "kind": "agent_notification", "agentId": "other", "event": "permission-required",
        });
        let update =
            json!({ "kind": "change_request_update", "url": "https://git/merge_requests/1" });
        let senders = [user(), agent("known"), agent("other"), event, update];
        let items = senders.iter().map(|sender| item("a", sender, &json!({})));
        let queue = present(&shown(items.collect(), false), &BTreeSet::new(), &Known);
        let label = |waiting: &Waiting| waiting.sender.as_ref().map(|(_, label)| label.clone());
        let labels: Vec<_> = queue.waiting.iter().map(label).collect();
        let wanted = [
            None,
            Some("Sent by Fix it"),
            Some("Sent by Own"),
            Some("other needs permission"),
            Some("MR update"),
        ];
        assert_eq!(labels, wanted.map(|label| label.map(String::from)));
        let texts: Vec<_> = queue.waiting.iter().map(|one| &*one.text).collect();
        let long = "\n\n<b>\n text";
        let url = "https://git/merge_requests/1";
        assert_eq!(texts, [long, "<b> text", "<b> text", "<b> text", url]);
        let editable: Vec<_> = queue.waiting.iter().map(|one| one.can_edit).collect();
        assert_eq!(editable, [true, false, false, false, false]);
    }

    #[test]
    fn a_message_that_the_chat_shows_is_gone_from_here() {
        let items = || {
            let leaving = json!({ "state": "dispatching" });
            vec![item("a", &user(), &leaving), item("b", &user(), &json!({}))]
        };
        let queue = present(&shown(items(), true), &BTreeSet::new(), &Known);
        assert!(queue.is_paused);
        let busy: Vec<_> = queue.waiting.iter().map(|one| one.is_busy).collect();
        assert_eq!(busy, [true, false]);

        let queue = present(&shown(items(), true), &BTreeSet::from(["a", "b"]), &Known);
        assert_eq!(queue.waiting.len(), 1);
        assert_eq!(queue.waiting[0].id, "b");
        assert!(!queue.is_paused, "one is on its way");
    }

    #[test]
    fn what_the_box_would_lose_can_not_be_edited() {
        let file = json!({ "type": "text", "mimeType": "text/plain", "text": "a" });
        let more = json!({
            "providerSwitch": { "provider": "codex" }, "attachments": [file],
        });
        let queue = present(
            &shown(vec![item("a", &user(), &more)], false),
            &BTreeSet::new(),
            &Known,
        );
        assert!(!queue.waiting[0].can_edit);
        assert_eq!(
            queue.waiting[0].switch.as_deref(),
            Some("Switches to Codex")
        );
        // The provider comes back with the text.
        let more = json!({ "providerSwitch": { "provider": "codex" } });
        let items = vec![item("a", &user(), &more)];
        let queue = present(&shown(items, false), &BTreeSet::new(), &Known);
        assert!(queue.waiting[0].can_edit);
    }
}
