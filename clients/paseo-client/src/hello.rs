//! The first message of a connection, and how the daemon answers it.

use std::collections::HashSet;

use paseo_protocol::{
    ClientFrame, DaemonPermission, HelloClientInfo, WSClientType, WSHelloMessage,
    WSHelloMessageAuth, WSHelloMessageAuthPassword, WSHelloMessageAuthPasswordKind,
    WSHelloMessageCapabilities, WSHelloMessageType,
};
use serde_json::{Map, Value};

use crate::frames::CODEC;

const PROTOCOL_VERSION: i64 = 1;

/// What tells this client from others. The daemon keeps a session for each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientId(String);

impl ClientId {
    /// `None` if there is nothing but space.
    pub fn new(id: &str) -> Option<Self> {
        let id = id.trim();
        (!id.is_empty()).then(|| Self(id.into()))
    }
}

/// The password of a daemon. It never shows in logs.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    /// `None` if it is empty, which means that there is none.
    pub fn new(password: String) -> Option<Self> {
        (!password.is_empty()).then_some(Self(password))
    }

    /// The form that also fits in the request that opens the WebSocket. Not every password does.
    pub fn as_bearer(&self) -> Option<&str> {
        let fits = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
        self.0.chars().all(fits).then_some(self.0.as_str())
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password(…)")
    }
}

/// How this client presents itself.
#[derive(Debug, Clone)]
pub struct Introduction {
    pub client: ClientId,
    pub kind: WSClientType,
    pub password: Option<Password>,
    pub app_version: Option<String>,
    pub about: Option<HelloClientInfo>,
    /// The only things it may do. `None` for all that the daemon allows.
    pub permissions: Option<Vec<DaemonPermission>>,
    pub abilities: Abilities,
}

/// What this client can do beyond what every current client can.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Abilities {
    /// It can show workspaces that belong to no project.
    pub projectless_workspaces: bool,
    /// It asks the user when a workspace that is put away would lose something.
    pub archive_warnings: bool,
    /// It can show archived subagents of a provider.
    pub archived_subagents: bool,
}

impl Introduction {
    pub fn new(client: ClientId, kind: WSClientType) -> Self {
        Self {
            client,
            kind,
            password: None,
            app_version: None,
            about: None,
            permissions: None,
            abilities: Abilities::default(),
        }
    }

    pub(crate) fn message(&self, compresses: bool) -> ClientFrame {
        let auth = self.password.as_ref().map(|password| {
            WSHelloMessageAuth::Password(Box::new(WSHelloMessageAuthPassword {
                kind: WSHelloMessageAuthPasswordKind::default(),
                password: password.0.clone(),
            }))
        });
        ClientFrame::Hello(Box::new(WSHelloMessage {
            r#type: WSHelloMessageType::Hello,
            session_permissions: self.permissions.clone(),
            routed: None,
            host_link: None,
            producer: None,
            client_id: self.client.0.clone(),
            client_type: self.kind,
            protocol_version: PROTOCOL_VERSION,
            auth,
            app_version: self.app_version.clone(),
            client_info: self.about.clone(),
            capabilities: Some(self.abilities.message(compresses)),
        }))
    }
}

impl Abilities {
    fn message(self, compresses: bool) -> WSHelloMessageCapabilities {
        let yes = Some(true);
        let when = |able: bool| able.then_some(true);
        // The protocol's own rules do not name these, so its types do not either.
        let mut extra: Map<String, Value> = [
            "agent_active_turn_behaviors",
            "terminal_chunked_replay",
            "binary_chunking_v1",
            "owned_subscriptions",
            "projected_subagent_timeline",
            "workspace_setup_blocked",
            "workspace_setup_observation",
            "plugin_binary_payloads",
            "workspace_waiting_status",
        ]
        .into_iter()
        .map(|name| (name.to_owned(), Value::Bool(true)))
        .collect();
        if self.archived_subagents {
            extra.insert("provider_subagent_archive".into(), Value::Bool(true));
        }
        WSHelloMessageCapabilities {
            voice: None,
            hello_rejection: yes,
            evolvable_hello_rejection: yes,
            push_notifications: None,
            explicit_event_subscriptions: yes,
            all_providers: yes,
            reasoning_merge_enum: yes,
            selective_agent_timeline: yes,
            custom_mode_icons: yes,
            terminal_reflowable_snapshot: yes,
            provider_subagents: yes,
            project_updates: yes,
            compact_provider_snapshots: yes,
            provider_snapshot_references: yes,
            timeline_replacement_invalidation: yes,
            timeline_rewind_operations: yes,
            timeline_notifications: yes,
            plugin_timeline_items: yes,
            timeline_provider_switches: yes,
            background_agents: yes,
            projectless_workspaces: when(self.projectless_workspaces),
            workspace_archive_warnings: when(self.archive_warnings),
            browser_host: None,
            frame_codecs: compresses.then(|| vec![CODEC.into()]),
            extra,
        }
    }
}

/// What the daemon says about itself when it takes the client in.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerInfo {
    pub server_id: String,
    pub hostname: Option<String>,
    pub version: Option<String>,
    /// Everything it said, with these three.
    pub all: Map<String, Value>,
}

impl ServerInfo {
    /// Reads the payload of a status message. `None` if it is another status.
    pub(crate) fn read(status: &str, said: &Map<String, Value>) -> Option<Self> {
        let optional = |name: &str, fits: fn(&Value) -> bool| said.get(name).is_none_or(fits);
        let text = |name: &str| {
            let text = said.get(name)?.as_str()?.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        let fits = status == "server_info"
            && optional("protocolVersion", |version| {
                version
                    .as_f64()
                    .is_some_and(|version| version.fract() == 0.0)
            })
            && optional("machineKind", |kind| kind.is_string() || kind.is_null())
            && optional("sourceId", Value::is_string)
            && optional("desktopManaged", Value::is_boolean)
            && optional("features", Value::is_object);
        Some(Self {
            server_id: text("serverId").filter(|_| fits)?,
            hostname: text("hostname"),
            version: text("version"),
            all: said.clone(),
        })
    }

    /// Whether the daemon has a feature, by its name in the protocol.
    pub fn can(&self, feature: &str) -> bool {
        self.feature(feature) == Some(&Value::Bool(true))
    }

    pub(crate) fn compresses(&self) -> bool {
        let codecs = self.feature("frameCodecs").and_then(Value::as_array);
        codecs.is_some_and(|codecs| codecs.iter().any(|codec| codec == CODEC))
    }

    fn feature(&self, name: &str) -> Option<&Value> {
        self.all.get("features")?.get(name)
    }
}

const LONGEST_WORD: usize = 64;
const MOST_WAYS: usize = 16;
const LONGEST_MESSAGE: usize = 200;

/// Why the daemon did not take the client in. The words come from the other side, so they are cut
/// and cleaned before anybody shows them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", self.describe())]
pub struct Rejection {
    pub reason: String,
    /// The ways to sign in that it would take.
    pub accepts: Vec<String>,
    pub message: Option<String>,
}

impl Rejection {
    pub(crate) fn new(reason: &str, accepts: &[String], message: Option<&str>) -> Self {
        let mut reason = word(reason);
        if reason.is_empty() {
            reason = "connection_refused".into();
        }
        let mut seen = HashSet::new();
        let accepts = accepts
            .iter()
            .filter(|_| reason != "incompatible_protocol")
            .map(|way| word(way))
            .filter(|way| !way.is_empty() && seen.insert(way.clone()))
            .take(MOST_WAYS)
            .collect();
        let message = message
            .map(|message| clean(message, true))
            .map(|message| message.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|message| !message.is_empty())
            .map(
                |message| match message.char_indices().nth(LONGEST_MESSAGE) {
                    Some(_) => {
                        let kept: String = message.chars().take(LONGEST_MESSAGE - 1).collect();
                        format!("{}…", kept.trim_end())
                    }
                    None => message,
                },
            );
        Self {
            reason,
            accepts,
            message,
        }
    }

    /// Older daemons only close the connection.
    pub(crate) fn from_close(code: Option<u16>, reason: &str) -> Option<Self> {
        let password = ["password".to_owned()];
        match reason {
            "Password required" => Some(Self::new("password_required", &password, None)),
            "Incorrect password" => Some(Self::new("incorrect_password", &password, None)),
            _ if reason == "Incompatible protocol version"
                || code == Some(4003)
                    && reason.to_lowercase().contains("incompatible protocol") =>
            {
                Some(Self::new("incompatible_protocol", &[], None))
            }
            _ => None,
        }
    }

    pub fn describe(&self) -> String {
        match self.reason.as_str() {
            "password_required" => "Password required".into(),
            "incorrect_password" => "Incorrect password".into(),
            "incompatible_protocol" => "Incompatible protocol version".into(),
            other => format!("Connection refused ({other})"),
        }
    }

    /// Whether another password could help.
    pub fn is_about_password(&self) -> bool {
        matches!(
            self.reason.as_str(),
            "password_required" | "incorrect_password"
        )
    }
}

fn word(text: &str) -> String {
    let text = clean(text, false);
    text.trim().chars().take(LONGEST_WORD).collect()
}

/// Removes colors for terminals, control characters, and marks that change how text runs.
fn clean(text: &str, breaks_become_spaces: bool) -> String {
    let mut rest = text.chars().peekable();
    let mut clean = String::new();
    while let Some(c) = rest.next() {
        match c {
            '\u{1b}' if rest.peek() == Some(&'[') => {
                rest.next();
                rest.by_ref().find(|c| ('@'..='~').contains(c));
            }
            '\t'..='\r' if breaks_become_spaces => clean.push(' '),
            '\0'..='\u{1f}'
            | '\u{7f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{61c}'
            | '\u{feff}' => {}
            c => clean.push(c),
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_words_of_a_rejection_are_cleaned_and_cut() {
        let mut ways: Vec<String> = [" password ", "password", "", "   ", "invite"]
            .map(String::from)
            .into();
        ways.extend((0..20).map(|i| format!("kind_{i}_{}", "x".repeat(70))));
        let rejection = Rejection::new(
            &format!("  {}  ", "r".repeat(80)),
            &ways,
            Some(
                "Line 1\n\t\u{1b}[31mVisit https://evil.test\u{1b}[0m \u{202e}\u{200b}\u{61c}\u{feff}\u{7}  now",
            ),
        );
        assert_eq!(rejection.reason.chars().count(), 64);
        assert_eq!(rejection.accepts.len(), 16);
        assert_eq!(rejection.accepts[..2], ["password", "invite"]);
        assert_eq!(rejection.accepts[2].chars().count(), 64);
        assert_eq!(
            rejection.message.as_deref(),
            Some("Line 1 Visit https://evil.test now")
        );

        let long = Rejection::new("maintenance", &[], Some(&"🚀".repeat(250)));
        let long = long.message.unwrap();
        assert_eq!(long.chars().count(), 200);
        assert!(long.ends_with('…'));

        let blank = Rejection::new("maintenance", &[], Some("  \u{202e}\u{200b}\n\r\t  "));
        assert_eq!(blank.message, None);
        let old = Rejection::new("incompatible_protocol", &ways, None);
        assert_eq!(old.accepts, [""; 0]);
        assert_eq!(Rejection::new(" ", &[], None).reason, "connection_refused");
    }

    #[test]
    fn older_daemons_reject_by_closing() {
        let reason = |code, reason| Rejection::from_close(code, reason).map(|found| found.reason);
        assert_eq!(
            reason(Some(4401), "Password required").as_deref(),
            Some("password_required")
        );
        assert_eq!(
            reason(None, "Incorrect password").as_deref(),
            Some("incorrect_password")
        );
        assert_eq!(
            reason(Some(4003), "An incompatible protocol").as_deref(),
            Some("incompatible_protocol")
        );
        assert_eq!(reason(Some(1001), "An incompatible protocol"), None);
        assert_eq!(reason(Some(1001), "Restarting"), None);
    }

    #[test]
    fn a_password_only_goes_in_the_opening_request_if_it_fits() {
        let bearer = |password: &str| {
            let password = Password::new(password.into())?;
            password.as_bearer().map(String::from)
        };
        assert_eq!(bearer("abc-1.2~").as_deref(), Some("abc-1.2~"));
        assert_eq!(bearer("two words"), None);
        assert_eq!(bearer("pässword"), None);
        assert_eq!(bearer(""), None);
        let shown = format!("{:?}", Password::new("hidden".into()));
        assert!(!shown.contains("hidden"));
    }

    #[test]
    fn a_daemon_introduces_itself() {
        let read = |said: Value| ServerInfo::read("server_info", said.as_object().unwrap());
        let info = read(json!({
            "serverId": " srv_1 ", "hostname": " ", "version": "0.22.4",
            "features": { "directorySync": true, "frameCodecs": ["other", "deflate-raw"] },
        }))
        .unwrap();
        assert_eq!(info.server_id, "srv_1");
        assert_eq!(info.hostname, None);
        assert_eq!(info.version.as_deref(), Some("0.22.4"));
        assert!(info.can("directorySync") && !info.can("other") && info.compresses());
        assert_eq!(read(json!({ "serverId": "" })), None);
        assert_eq!(read(json!({ "serverId": "a", "features": [] })), None);
        assert_eq!(
            read(json!({ "serverId": "a", "protocolVersion": 1.5 })),
            None
        );
        assert_eq!(ServerInfo::read("restart_requested", &Map::new()), None);
    }
}
