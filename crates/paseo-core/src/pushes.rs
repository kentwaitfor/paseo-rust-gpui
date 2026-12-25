//! Messages to phones that do not run the app just now: which phones get one, and what it says.

use serde_json::{Map, Value, json};

/// A phone that is not heard of for this long gets no more messages.
const LEASE_MS: i64 = 48 * 60 * 60 * 1000;
/// Takes the place of a text that must not leave the daemon.
const HIDDEN: &str = "Open Paseo to view.";

/// What a message is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    AgentPermission,
    AgentError,
    AgentFinished,
    TerminalNeedsInput,
    TerminalFinished,
}

/// What the phone shows, and what its app needs to open the right screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub title: String,
    pub body: String,
    pub data: Map<String, Value>,
}

impl Message {
    /// The message without texts and paths, for a user who wants none of them to leave the daemon.
    fn hide(&self, kind: Kind) -> Self {
        use Kind::*;
        let shown: &[&str] = match kind {
            AgentPermission | AgentError | AgentFinished => &["serverId", "agentId"],
            TerminalNeedsInput | TerminalFinished => &["serverId", "workspaceId", "terminalId"],
        };
        let mut data = self.data.clone();
        data.retain(|name, _| shown.contains(&name.as_str()));
        Self {
            title: self.title.clone(),
            body: HIDDEN.into(),
            data,
        }
    }
}

/// What the user of a phone wants to hear about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preferences {
    enabled: bool,
    hides_previews: bool,
    agent_permission: bool,
    agent_error: bool,
    agent_finished: bool,
    terminal_needs_input: bool,
    terminal_finished: bool,
    plugins: bool,
    /// Plugins that the user wants to hear nothing of.
    muted: Vec<String>,
}

impl Preferences {
    /// What is missing or makes no sense is as in Paseo's app.
    pub fn read(raw: &Value) -> Self {
        let flag = |path: &str, usual| raw.pointer(path).and_then(Value::as_bool).unwrap_or(usual);
        let muted = raw.pointer("/plugins/muted").and_then(Value::as_array);
        let muted = muted.into_iter().flatten().filter_map(Value::as_str);
        let muted = muted.map(str::trim).filter(|plugin| !plugin.is_empty());
        let mut muted: Vec<String> = muted.map(str::to_owned).collect();
        muted.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        muted.dedup();
        Self {
            enabled: flag("/enabled", true),
            hides_previews: flag("/hidePreviews", false),
            agent_permission: flag("/events/agentPermission", true),
            agent_error: flag("/events/agentError", true),
            agent_finished: flag("/events/agentFinished", false),
            terminal_needs_input: flag("/events/terminalNeedsInput", true),
            terminal_finished: flag("/events/terminalFinished", false),
            plugins: flag("/plugins/enabled", true),
            muted,
        }
    }

    /// For an app from before version 0.18, which cannot say what its user wants.
    fn of_old_app() -> Self {
        Self {
            agent_error: false,
            agent_finished: true,
            terminal_finished: true,
            ..Self::read(&Value::Null)
        }
    }

    pub fn write(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "hidePreviews": self.hides_previews,
            "events": {
                "agentPermission": self.agent_permission,
                "agentError": self.agent_error,
                "agentFinished": self.agent_finished,
                "terminalNeedsInput": self.terminal_needs_input,
                "terminalFinished": self.terminal_finished,
            },
            "plugins": { "enabled": self.plugins, "muted": self.muted },
        })
    }

    fn wants(&self, kind: Kind) -> bool {
        self.enabled
            && match kind {
                Kind::AgentPermission => self.agent_permission,
                Kind::AgentError => self.agent_error,
                Kind::AgentFinished => self.agent_finished,
                Kind::TerminalNeedsInput => self.terminal_needs_input,
                Kind::TerminalFinished => self.terminal_finished,
            }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone {
    /// Its address at the push service.
    pub token: String,
    /// In milliseconds since 1970, as all times here.
    pub expires_at: i64,
    /// `None` if its app has not said.
    pub preferences: Option<Preferences>,
}

/// Every phone that wants messages, the one that came first at the front.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Phones(Vec<Phone>);

impl Phones {
    /// A later phone with the same address counts instead of an earlier one.
    pub fn new(phones: impl IntoIterator<Item = Phone>) -> Self {
        let mut all = Self::default();
        for phone in phones {
            all.put(phone);
        }
        all
    }

    pub fn all(&self) -> &[Phone] {
        &self.0
    }

    fn put(&mut self, phone: Phone) {
        match self.0.iter_mut().find(|known| known.token == phone.token) {
            Some(known) => *known = phone,
            None => self.0.push(phone),
        }
    }

    /// The phones after this one was heard of. `None` if that changes nothing worth saving.
    pub fn renewed(&self, token: &str, preferences: Option<&Value>, now: i64) -> Option<Self> {
        let token = token.trim();
        if token.is_empty() {
            return None;
        }
        let known = self.0.iter().find(|phone| phone.token == token);
        let before = known.and_then(|phone| phone.preferences.as_ref());
        let chosen = preferences.map(|raw| {
            let mut chosen = Preferences::read(raw);
            // An app from before version 0.22 does not know this choice, so it cannot take it back.
            if raw.get("hidePreviews").is_none() {
                chosen.hides_previews = before.is_some_and(|before| before.hides_previews);
            }
            chosen
        });
        let is_new_choice = chosen.is_some() && chosen.as_ref() != before;
        if known.is_some_and(|phone| phone.expires_at - now > LEASE_MS / 2) && !is_new_choice {
            return None;
        }
        let preferences = chosen.or_else(|| before.cloned());
        let mut renewed = self.clone();
        renewed.put(Phone {
            token: token.into(),
            expires_at: now + LEASE_MS,
            preferences,
        });
        Some(renewed)
    }

    /// The phones without this one. `None` if it is not there.
    pub fn without(&self, token: &str) -> Option<Self> {
        let mut left = self.clone();
        left.0.retain(|phone| phone.token != token.trim());
        (left != *self).then_some(left)
    }

    /// The phones that were heard of lately. `None` if those are all.
    pub fn active(&self, now: i64) -> Option<Self> {
        let mut left = self.clone();
        left.0.retain(|phone| phone.expires_at > now);
        (left != *self).then_some(left)
    }

    /// Who gets the message, and in which form.
    pub fn addressed(&self, message: &Message, kind: Kind) -> Vec<(Vec<String>, Message)> {
        let (mut open, mut hidden) = (vec![], vec![]);
        for phone in &self.0 {
            let old = Preferences::of_old_app;
            let preferences = phone.preferences.clone().unwrap_or_else(old);
            if !preferences.wants(kind) {
                continue;
            }
            let tokens = match preferences.hides_previews {
                true => &mut hidden,
                false => &mut open,
            };
            tokens.push(phone.token.clone());
        }
        let both = [(open, message.clone()), (hidden, message.hide(kind))];
        both.into_iter()
            .filter(|(tokens, _)| !tokens.is_empty())
            .collect()
    }
}

/// A phone from the time when Paseo saved only addresses. It counts from now on.
pub fn from_address(token: &str, known: &Phones, now: i64) -> Option<Phone> {
    let token = token.trim();
    let before = known.0.iter().find(|phone| phone.token == token);
    (!token.is_empty()).then(|| Phone {
        token: token.into(),
        expires_at: now + LEASE_MS,
        preferences: before.and_then(|phone| phone.preferences.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000_000;

    fn with(preferences: Option<Value>) -> Phones {
        let phones = Phones::default().renewed(" p ", preferences.as_ref(), NOW);
        phones.unwrap()
    }

    fn tokens(phones: &Phones, kind: Kind) -> usize {
        let message = Message {
            title: "t".into(),
            body: "b".into(),
            data: Map::new(),
        };
        let all = phones.addressed(&message, kind);
        all.iter().map(|(tokens, _)| tokens.len()).sum()
    }

    #[test]
    fn a_phone_counts_for_two_days_after_it_was_heard_of() {
        let phones = with(None);
        assert_eq!(phones.0[0].token, "p");
        assert_eq!(phones.active(NOW + LEASE_MS - 1), None);
        assert_eq!(phones.active(NOW + LEASE_MS), Some(Phones::default()));
        // It is not saved each time.
        assert_eq!(phones.renewed("p", None, NOW + LEASE_MS / 2 - 1), None);
        let later = phones.renewed("p", None, NOW + LEASE_MS / 2).unwrap();
        assert_eq!(later.0[0].expires_at, NOW + LEASE_MS / 2 + LEASE_MS);
        assert_eq!(phones.renewed("  ", None, NOW), None);
        assert_eq!(phones.without("q"), None);
        assert_eq!(phones.without(" p"), Some(Phones::default()));
    }

    #[test]
    fn a_phone_hears_only_what_its_user_wants() {
        use Kind::*;
        let heard = |phones: Phones| {
            let all = [
                AgentPermission,
                AgentError,
                AgentFinished,
                TerminalNeedsInput,
                TerminalFinished,
            ];
            all.map(|kind| tokens(&phones, kind))
        };
        assert_eq!(heard(with(None)), [1, 0, 1, 1, 1]);
        assert_eq!(heard(with(Some(json!({})))), [1, 1, 0, 1, 0]);
        assert_eq!(heard(with(Some(json!({ "enabled": false })))), [0; 5]);
        let own = json!({ "events": { "agentFinished": true, "agentPermission": false } });
        assert_eq!(heard(with(Some(own))), [0, 1, 1, 1, 0]);
    }

    #[test]
    fn a_choice_stays_until_the_app_makes_another() {
        let hides = json!({ "hidePreviews": true, "plugins": { "muted": ["b", " a", "b", ""] } });
        let phones = with(Some(hides.clone()));
        let saved = phones.0[0].preferences.clone().unwrap();
        assert_eq!(saved.muted, ["a", "b"]);
        assert_eq!(Preferences::read(&saved.write()), saved);
        assert_eq!(phones.renewed("p", Some(&hides), NOW), None);
        // An old app that says something else leaves this as it is.
        let next = phones.renewed("p", Some(&json!({ "enabled": false })), NOW);
        let next = next.unwrap().0[0].preferences.clone().unwrap();
        assert!(next.hides_previews && !next.enabled && next.muted.is_empty());
        let shows = json!({ "hidePreviews": false });
        let next = phones.renewed("p", Some(&shows), NOW).unwrap();
        assert!(!next.0[0].preferences.as_ref().unwrap().hides_previews);
        // Without a choice the last one counts.
        let later = phones.renewed("p", None, NOW + LEASE_MS).unwrap();
        assert_eq!(later.0[0].preferences, Some(saved));
    }

    #[test]
    fn hidden_messages_have_no_texts_and_no_paths() {
        let hides = json!({ "hidePreviews": true });
        let phones = with(Some(hides)).renewed("open", None, NOW).unwrap();
        let data = json!({ "serverId": "s", "terminalId": "t", "cwd": "/a", "workspaceId": "w" });
        let message = Message {
            title: "Terminal needs input".into(),
            body: "secret".into(),
            data: data.as_object().unwrap().clone(),
        };
        let sent = phones.addressed(&message, Kind::TerminalNeedsInput);
        assert_eq!(sent[0], (vec!["open".into()], message.clone()));
        let (tokens, hidden) = &sent[1];
        assert_eq!(tokens, &["p"]);
        assert_eq!(hidden.title, message.title);
        assert_eq!(hidden.body, HIDDEN);
        let left = json!({ "serverId": "s", "terminalId": "t", "workspaceId": "w" });
        assert_eq!(Value::Object(hidden.data.clone()), left);
        // About an agent, not even the workspace.
        let data = json!({ "serverId": "s", "workspaceId": "w", "agentId": "a", "reason": "x" });
        let data = data.as_object().unwrap().clone();
        let hidden = Message { data, ..message }.hide(Kind::AgentFinished);
        let left = json!({ "serverId": "s", "agentId": "a" });
        assert_eq!(Value::Object(hidden.data), left);
    }

    #[test]
    fn an_old_address_counts_from_now_on() {
        let known = with(Some(json!({ "enabled": false })));
        let phone = from_address(" p", &known, NOW + 5).unwrap();
        assert_eq!(phone.expires_at, NOW + 5 + LEASE_MS);
        assert!(phone.preferences.is_some());
        assert_eq!(from_address(" ", &known, NOW), None);
    }
}
