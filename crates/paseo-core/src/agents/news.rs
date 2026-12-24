//! What an agent reads about another agent that it follows, and about its own messages.

use serde_json::json;

use super::Request;
use super::letters::Event;
use crate::timeline::plain_text::is_space;

/// The longest answer and the longest error that are told in full, in UTF-16 units.
const ANSWER: usize = 4000;
const ERROR: usize = 2000;

/// Something that happened to an agent, told to one that follows it.
#[derive(Debug, Clone, Copy)]
pub struct News<'a> {
    pub agent: &'a str,
    /// The daemon that has the agent.
    pub server: &'a str,
    pub title: &'a str,
    pub what: What<'a>,
    /// The last thing that the agent said.
    pub answer: Option<&'a str>,
}

#[derive(Debug, Clone, Copy)]
pub enum What<'a> {
    Finished,
    Failed(Option<&'a str>),
    Canceled(Option<&'a str>),
    Asks(&'a Request),
    Gone(End),
    /// It was gone before it got the message with this id.
    Missed(End, &'a str),
    /// The daemon that has the agent is no longer known here.
    HostRemoved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Archived,
    Deleted,
}

impl End {
    fn words(self) -> &'static str {
        match self {
            Self::Archived => "was archived",
            Self::Deleted => "was deleted",
        }
    }
}

impl News<'_> {
    pub fn event(&self) -> Event {
        match self.what {
            What::Finished => Event::Finished,
            What::Failed(_) | What::Canceled(_) | What::HostRemoved => Event::Failed,
            What::Asks(_) => Event::NeedsPermission,
            What::Gone(_) | What::Missed(..) => Event::Closed,
        }
    }

    pub fn text(&self) -> String {
        let Self {
            agent,
            server,
            title,
            what,
            answer,
        } = *self;
        let (words, details) = match what {
            What::HostRemoved => {
                return format!(
                    "Host {server} was removed.\n\nStatus of agent {agent} ({title}) is \
                     unknown.\n\nServer: {server}\n\nYour subscription to this agent has been \
                     removed."
                );
            }
            What::Missed(end, message) => {
                let name = if title.is_empty() || title == agent {
                    agent.to_owned()
                } else {
                    format!("{agent} ({title})")
                };
                return format!(
                    "Agent {name} {} before your queued message ({message}) was delivered.\n\n\
                     Server: {server}",
                    end.words()
                );
            }
            What::Finished => ("finished", None),
            What::Failed(error) => ("errored", error.and_then(reason)),
            What::Canceled(error) => ("was canceled", error.and_then(reason)),
            What::Asks(request) => ("needs permission", Some(question(agent, server, request))),
            What::Gone(end) => (
                end.words(),
                Some("Your subscription to this agent has been removed.".into()),
            ),
        };
        let mut parts = vec![
            format!("Agent {agent} ({title}) {words}."),
            format!("Server: {server}"),
        ];
        parts.extend(details);
        if let Some(answer) = answer.map(trim).filter(|answer| !answer.is_empty()) {
            let answer = cut(
                answer,
                ANSWER,
                "; use get_agent_activity for the full response",
            );
            parts.push(format!("<agent-response>\n{answer}\n</agent-response>"));
        }
        parts.join("\n\n")
    }
}

fn reason(error: &str) -> Option<String> {
    let error = trim(error);
    (!error.is_empty()).then(|| format!("Error: {}", cut(error, ERROR, "")))
}

fn question(agent: &str, server: &str, request: &Request) -> String {
    let request = json!({
        "agentId": agent,
        "serverId": server,
        "requestId": request.id,
        "request": request,
    });
    format!(
        "Respond with `respond_to_permission` using the `agentId` and `requestId` below.\n\n\
         <permission-request>\n{request:#}\n</permission-request>"
    )
}

fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

fn cut(text: &str, limit: usize, advice: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let Some(rest) = units.len().checked_sub(limit).filter(|&rest| rest > 0) else {
        return text.into();
    };
    let start = String::from_utf16_lossy(&units[..limit]);
    format!("{start}\n[truncated {rest} chars{advice}]")
}

/// What the sender wants if the other agent is in the middle of a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haste {
    /// Wait until the turn ends.
    Queue,
    /// Enter the turn.
    Steer,
    /// Replace the turn.
    Interrupt,
}

/// The other agent, when it gets a message.
#[derive(Debug, Clone, Copy)]
pub struct Receiver {
    /// A turn runs or starts.
    pub working: bool,
    /// Its provider can take a message into a running turn.
    pub steerable: bool,
    /// The message does not wait for others that may follow it.
    pub at_once: bool,
}

/// For a prompt that no agent sent.
pub const QUEUED: &str = "Accepted into the queue. Ordinary prompts wait for an active turn to end. Some provider commands can run alongside an active turn. A separate steer or interrupt sends its own prompt and leaves this prompt queued.";

/// Tells the sender what happens to its message, and how to change that.
pub fn about_message(haste: Haste, to: Receiver) -> &'static str {
    match (haste, to.working) {
        (Haste::Queue, false) if !to.at_once => {
            "Queued. The agent is idle, so your message starts a turn in about 2 seconds."
        }
        (_, false) => "The agent is idle, so your message starts a turn now.",
        (Haste::Queue, true) if to.steerable => {
            "Queued, not delivered yet. The agent is working and reads your message when its current turn ends. If the message cannot wait, send a short follow-up with activeTurnBehavior \"steer\" (it joins the running turn) or \"interrupt\" (it stops the turn and starts a new one). The follow-up carries this message ahead of it, so do not send this message again."
        }
        (Haste::Queue, true) => {
            "Queued, not delivered yet. The agent is working and reads your message when its current turn ends. If the message cannot wait, send a short follow-up with activeTurnBehavior \"interrupt\" (it stops the turn and starts a new one). This agent's provider cannot steer, so \"steer\" also waits until the current turn ends. The follow-up carries this message ahead of it, so do not send this message again."
        }
        (Haste::Interrupt, true) => {
            "Interrupting the running turn. A new turn starts with your message."
        }
        (Haste::Steer, true) if to.steerable => {
            "Steering the running turn. The agent reads your message at its next step and keeps working."
        }
        (Haste::Steer, true) => {
            "This agent's provider cannot steer, so your message is queued until the running turn ends."
        }
    }
}

/// Tells an agent that follows others how to wait for them. If its provider cannot steer, news
/// only reaches it after its turn, so it must not wait inside of the turn.
pub fn about_waiting(steerable: bool) -> &'static str {
    if steerable {
        "Do not poll for status; continue with other work or end your turn until updates arrive."
    } else {
        "Updates reach you when your current turn ends, not before. If you need one sooner, use get_agent_status or get_agent_activity."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(title: &str, what: What, answer: Option<&str>) -> String {
        let news = News {
            agent: "a",
            server: "s",
            title,
            what,
            answer,
        };
        news.text()
    }

    #[test]
    fn a_follower_reads_the_end_of_a_turn() {
        assert_eq!(
            told("T", What::Finished, Some(" done\n")),
            "Agent a (T) finished.\n\nServer: s\n\n<agent-response>\ndone\n</agent-response>"
        );
        assert_eq!(
            told("T", What::Canceled(Some(" ")), Some(" ")),
            "Agent a (T) was canceled.\n\nServer: s"
        );
        let long = "é".repeat(ERROR + 3);
        let failed = told("T", What::Failed(Some(&long)), None);
        assert!(failed.ends_with("é\n[truncated 3 chars]"), "{failed}");
        let long = "é".repeat(ANSWER + 1);
        let end = "é\n[truncated 1 chars; use get_agent_activity for the full response]\n</agent-response>";
        assert!(told("T", What::Finished, Some(&long)).ends_with(end));
    }

    #[test]
    fn a_follower_reads_that_an_agent_is_gone() {
        assert_eq!(
            told("T", What::Gone(End::Deleted), None),
            "Agent a (T) was deleted.\n\nServer: s\n\nYour subscription to this agent has been \
             removed."
        );
        let missed = What::Missed(End::Archived, "m");
        let text = "was archived before your queued message (m) was delivered.\n\nServer: s";
        assert_eq!(told("T", missed, None), format!("Agent a (T) {text}"));
        assert_eq!(told("a", missed, None), format!("Agent a {text}"));
    }

    #[test]
    fn a_follower_can_answer_a_question() {
        let request = json!({ "id": "r", "provider": "p", "name": "Bash", "kind": "tool" });
        let request = serde_json::from_value(request).unwrap();
        let text = told("T", What::Asks(&request), None);
        let json = text.split("<permission-request>\n").nth(1).unwrap();
        let json = json.strip_suffix("\n</permission-request>").unwrap();
        assert!(
            json.starts_with(
                "{\n  \"agentId\": \"a\",\n  \"serverId\": \"s\",\n  \"requestId\": \"r\""
            ),
            "{json}"
        );
    }
}
