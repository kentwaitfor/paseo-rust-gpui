//! What `paseo.pid` says. The daemon writes it and the app only reads it.

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::Value;

/// How many milliseconds the time of the last boot can be off, because some systems tell it in
/// whole seconds.
const BOOT_TOLERANCE: i64 = 5_000;

/// The number of a process. Never 0 or below, because a signal to those reaches a whole group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "i32")]
pub struct Pid(i32);

impl Pid {
    pub fn new(number: i32) -> Option<Self> {
        (number > 0).then_some(Self(number))
    }

    pub fn number(self) -> i32 {
        self.0
    }

    /// The first process of the system can't be a daemon.
    pub(crate) fn is_first(self) -> bool {
        self.0 == 1
    }
}

impl TryFrom<i32> for Pid {
    type Error = &'static str;

    fn try_from(number: i32) -> Result<Self, Self::Error> {
        Self::new(number).ok_or("a process number is above 0")
    }
}

/// One daemon. The system gives the number of an ended process to another one, so only the number
/// and the time together name it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub pid: Pid,
    pub started_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lock {
    pub instance: Instance,
    /// Where the daemon listens, as soon as it is ready.
    pub listen: Option<String>,
    pub owner_endpoint: Option<String>,
    pub server_id: Option<String>,
    pub host_name: String,
    pub desktop_managed: bool,
    /// Linux names each boot.
    pub boot_id: Option<String>,
}

impl Lock {
    /// As strict as Paseo: a file with a wrong or a missing part names nobody.
    pub fn parse(text: &str) -> Option<Self> {
        let all: Value = serde_json::from_str(text).ok()?;
        let text = |name: &str| all[name].as_str().map(str::to_owned);
        let is_text = |name: &str| all.get(name).is_none_or(Value::is_string);
        let is_text_or_null = |name: &str| all[name].is_null() || all[name].is_string();
        let is_whole = all["uid"].is_number()
            && all.get("listen").is_some()
            && is_text_or_null("listen")
            && is_text_or_null("serverId")
            && is_text("ownerEndpoint")
            && is_text("bootId")
            && all.get("desktopManaged").is_none_or(Value::is_boolean)
            && all
                .get("heartbeat")
                .is_none_or(|it| *it == Value::Bool(true));
        if !is_whole {
            return None;
        }
        Some(Self {
            listen: text("listen"),
            owner_endpoint: text("ownerEndpoint").filter(|at| !at.is_empty()),
            server_id: text("serverId"),
            host_name: text("hostname")?,
            desktop_managed: all["desktopManaged"] == Value::Bool(true),
            boot_id: text("bootId").filter(|id| !id.is_empty()),
            instance: serde_json::from_value(all).ok()?,
        })
    }

    /// No process is older than the boot it runs under, so a file from another boot is abandoned,
    /// even if its number is in use again.
    pub(crate) fn is_of_this_boot(&self, boot_id: Option<&str>, booted_at: Timestamp) -> bool {
        if let (Some(id), Some(now)) = (&self.boot_id, boot_id) {
            return id == now;
        }
        let Ok(started) = self.instance.started_at.parse::<Timestamp>() else {
            return true;
        };
        started.as_millisecond() >= booted_at.as_millisecond() - BOOT_TOLERANCE
    }
}
