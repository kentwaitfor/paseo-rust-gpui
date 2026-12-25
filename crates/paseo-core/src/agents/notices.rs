//! Tells the user that something waits for them: what the notice says, and which screen shows it.

use serde_json::to_string;

use super::{Reason, Request, RequestKind};
use crate::timeline::plain_text;

/// For this long after they last did something, the user counts as being at a screen.
const PRESENT_MS: i64 = 180_000;
/// The longest text of a notice, in UTF-16 units.
const LIMIT: usize = 220;

/// What a client says about its user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presence {
    pub visible: bool,
    /// The agent on the screen.
    pub agent: Option<String>,
    /// The terminal on the screen.
    pub terminal: Option<String>,
    /// When the user last did something there. `None` if the client's time makes no sense.
    pub active_at: Option<i64>,
}

/// What the user should look at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject<'a> {
    Agent(&'a str),
    Terminal(&'a str),
}

impl Subject<'_> {
    fn is_on_screen(self, presence: &Presence) -> bool {
        let (shown, id) = match self {
            Self::Agent(id) => (&presence.agent, id),
            Self::Terminal(id) => (&presence.terminal, id),
        };
        presence.visible && shown.as_deref() == Some(id)
    }
}

/// Who notifies the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipient {
    /// They look at the subject already.
    Nobody,
    /// The client in this place.
    Client(usize),
    /// They are at none of the clients.
    Away,
}

/// Picks the client that notifies the user, which is the one they used last.
pub fn recipient<'a>(
    clients: impl IntoIterator<Item = Option<&'a Presence>>,
    subject: Subject,
    now: i64,
) -> Recipient {
    let mut best: Option<(usize, i64)> = None;
    for (index, presence) in clients.into_iter().enumerate() {
        let Some(presence) = presence else { continue };
        // A clock that runs ahead does not make a client win.
        let Some(at) = presence.active_at.map(|at| at.min(now)) else {
            continue;
        };
        if now - at > PRESENT_MS {
            continue;
        }
        if subject.is_on_screen(presence) {
            return Recipient::Nobody;
        }
        if best.is_none_or(|(_, before)| at > before) {
            best = Some((index, at));
        }
    }
    best.map_or(Recipient::Away, |(index, _)| Recipient::Client(index))
}

pub fn title(reason: Reason) -> &'static str {
    match reason {
        Reason::Finished => "Agent finished",
        Reason::Error => "Agent needs attention",
        Reason::Permission => "Agent needs permission",
    }
}

/// The text of the notice. `message` is the agent's last one, and `request` what it asks.
pub fn body(reason: Reason, message: Option<&str>, request: Option<&Request>) -> String {
    let (text, otherwise) = match reason {
        Reason::Finished => (message.map(str::to_owned), "Finished working."),
        Reason::Error => (None, "Encountered an error."),
        Reason::Permission => (request.map(details), "Permission requested."),
    };
    let text = text.map(|text| plain_text::strip(&text));
    match text.filter(|text| !text.is_empty()) {
        Some(text) => shorten(text),
        None => otherwise.into(),
    }
}

fn details(request: &Request) -> String {
    let given = |text: &Option<String>| {
        let text = text.as_deref().map(str::trim);
        text.filter(|text| !text.is_empty()).map(str::to_owned)
    };
    let (title, description) = (given(&request.title), given(&request.description));
    let input = request
        .input
        .as_ref()
        .and_then(|input| to_string(input).ok());
    if let Some(description) = description {
        let first = title.or(input);
        return match first {
            Some(first) if first != description => format!("{first} - {description}"),
            _ => description,
        };
    }
    let metadata = || {
        let metadata = request.metadata.as_ref()?;
        to_string(metadata).ok()
    };
    let name = || Some(request.name.trim().to_owned()).filter(|name| !name.is_empty());
    let kind = match request.kind {
        RequestKind::Tool => "tool",
        RequestKind::Plan => "plan",
        RequestKind::Question => "question",
        RequestKind::Mode => "mode",
        RequestKind::Other => "other",
    };
    let details = title.or(input).or_else(metadata).or_else(name);
    details.unwrap_or_else(|| kind.into())
}

fn shorten(text: String) -> String {
    if text.encode_utf16().count() <= LIMIT {
        return text;
    }
    let mut left = LIMIT - 3;
    let fits = |letter: &char| {
        let size = letter.len_utf16();
        let fits = size <= left;
        left = left.saturating_sub(size);
        fits
    };
    let start: String = text.chars().take_while(fits).collect();
    format!("{}...", start.trim_end())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NOW: i64 = 1_000_000;

    fn at(ago: i64, visible: bool, agent: Option<&str>) -> Option<Presence> {
        Some(Presence {
            visible,
            agent: agent.map(str::to_owned),
            terminal: Some("t".into()),
            active_at: Some(NOW - ago),
        })
    }

    fn pick(clients: &[Option<Presence>]) -> Recipient {
        recipient(clients.iter().map(Option::as_ref), Subject::Agent("a"), NOW)
    }

    #[test]
    fn the_client_that_was_used_last_notifies_the_user() {
        let older = at(5_000, true, Some("b"));
        let newer = at(1_000, false, None);
        assert_eq!(
            pick(&[None, older.clone(), newer.clone()]),
            Recipient::Client(2)
        );
        assert_eq!(pick(&[newer.clone(), newer.clone()]), Recipient::Client(0));
        // A clock that runs ahead counts as now.
        assert_eq!(
            pick(&[at(0, true, None), at(-9_000, true, None)]),
            Recipient::Client(0)
        );
        assert_eq!(pick(&[at(PRESENT_MS, true, None)]), Recipient::Client(0));
        assert_eq!(pick(&[at(PRESENT_MS + 1, true, None)]), Recipient::Away);
        assert_eq!(pick(&[]), Recipient::Away);
    }

    #[test]
    fn nobody_is_told_while_the_user_looks_at_the_agent() {
        let other = at(0, true, None);
        assert_eq!(
            pick(&[other.clone(), at(9_000, true, Some("a"))]),
            Recipient::Nobody
        );
        // Behind another window, or long ago, they do not see it.
        assert_eq!(
            pick(&[other.clone(), at(9_000, false, Some("a"))]),
            Recipient::Client(0)
        );
        let gone = at(PRESENT_MS + 1, true, Some("a"));
        assert_eq!(pick(&[other.clone(), gone]), Recipient::Client(0));
        let terminal = |id| recipient([other.as_ref()], Subject::Terminal(id), NOW);
        assert_eq!(
            (terminal("t"), terminal("a")),
            (Recipient::Nobody, Recipient::Client(0))
        );
    }

    #[test]
    fn a_notice_shows_the_start_of_the_reply() {
        fn finished(text: Option<&str>) -> String {
            body(Reason::Finished, text, None)
        }
        assert_eq!(finished(None), "Finished working.");
        assert_eq!(finished(Some(" \n")), "Finished working.");
        assert_eq!(finished(Some("**All** done")), "All done");
        assert_eq!(finished(Some(&"é".repeat(220))), "é".repeat(220));
        let long = format!("{} {}", "a".repeat(216), "b".repeat(9));
        assert_eq!(finished(Some(&long)), format!("{}...", "a".repeat(216)));
        assert_eq!(
            body(Reason::Error, Some("x"), None),
            "Encountered an error."
        );
    }

    #[test]
    fn a_question_says_what_it_is_about() {
        let ask = |extra: serde_json::Value| {
            let mut request =
                json!({ "id": "r", "provider": "p", "name": " Bash ", "kind": "tool" });
            let (Some(fields), Some(extra)) = (request.as_object_mut(), extra.as_object()) else {
                panic!("not an object");
            };
            fields.extend(extra.clone());
            let request = serde_json::from_value(request).unwrap();
            body(Reason::Permission, None, Some(&request))
        };
        let input = json!({ "command": "ls" });
        assert_eq!(ask(json!({})), "Bash");
        assert_eq!(ask(json!({ "metadata": { "a": 1 } })), r#"{"a":1}"#);
        assert_eq!(ask(json!({ "input": input })), r#"{"command":"ls"}"#);
        let both = json!({ "input": input, "description": "List" });
        assert_eq!(ask(both), r#"{"command":"ls"} - List"#);
        let all = json!({ "title": "Run", "input": input, "description": "List" });
        assert_eq!(ask(all), "Run - List");
        assert_eq!(ask(json!({ "title": "Run", "description": "Run " })), "Run");
        assert_eq!(
            body(Reason::Permission, None, None),
            "Permission requested."
        );
    }
}
