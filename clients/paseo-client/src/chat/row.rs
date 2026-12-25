//! The rows of a chat.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::{
    AgentAttachment, AgentMessage, AgentMetric, AgentPermissionRequestPayloadDetail,
    AgentPermissionRequestPayloadMcp, AgentTimelineItemPayloadOptionFailedError,
    AgentTimelineItemPayloadProviderSwitch, Number, UploadedImage,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::prompts::Draft;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// Stays the same for as long as the row is there.
    pub id: String,
    /// `None` for what the daemon has not numbered, such as a prompt that is being sent.
    pub position: Option<Position>,
    pub turn: Option<String>,
    pub time: Time,
    /// Figures of the turn, on the row that ends it.
    pub metrics: Vec<AgentMetric>,
    pub content: Content,
}

/// Where a row is in the history of the chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    #[serde(with = "shared_text")]
    pub epoch: Arc<str>,
    /// Where it started. Rows are in this order.
    pub start: i64,
    /// The last number that changed it.
    pub seq: i64,
}

/// Milliseconds since 1970.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Time(pub i64);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Content {
    Prompt(Prompt),
    Reply(Reply),
    Thought(Thought),
    ToolCall(Box<ToolCall>),
    Tasks(TaskList),
    Notice(Notice),
    Compaction(Compaction),
    ProviderSwitch(Box<ProviderSwitch>),
    Plugin(Box<Plugin>),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prompt {
    pub text: String,
    /// The ID that the client which sent it gave to it.
    pub client_id: Option<String>,
    /// The ID that the daemon or the provider gave to it.
    pub message_id: Option<String>,
    /// Not kept with the chat on the disk.
    #[serde(skip)]
    pub images: Vec<Image>,
    /// Only known for prompts that this client sent.
    #[serde(skip)]
    pub attachments: Vec<AgentAttachment>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Image {
    /// The daemon has it.
    Uploaded(UploadedImage),
    /// It came from this device.
    Own(Picture),
}

/// A picture that the user adds to a prompt. Copies share the bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub id: String,
    pub name: Option<String>,
    /// The media type, such as `image/png`.
    pub mime: String,
    pub bytes: Arc<[u8]>,
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            id, mime, bytes, ..
        } = self;
        write!(f, "Picture({id}, {mime}, {} bytes)", bytes.len())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub text: String,
    pub message_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thought {
    pub text: String,
    pub is_streaming: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolCall {
    pub provider: String,
    pub call_id: String,
    pub name: String,
    pub mcp: Option<AgentPermissionRequestPayloadMcp>,
    pub status: ToolStatus,
    pub detail: AgentPermissionRequestPayloadDetail,
    pub metadata: Option<serde_json::Map<String, Value>>,
    /// Set if the call is a message to or from another agent.
    pub agent_message: Option<AgentMessage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToolStatus {
    Running,
    Completed,
    Canceled,
    Failed(AgentTimelineItemPayloadOptionFailedError),
}

/// The task list of an agent, and what is new in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskList {
    pub provider: String,
    pub tasks: Vec<Task>,
    pub news: TaskNews,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub text: String,
    pub completed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<TaskStatus>,
    #[serde(rename = "activeForm", skip_serializing_if = "Option::is_none")]
    pub active_form: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TaskNews {
    Created { count: usize },
    Added { task: String },
    Started { task: String },
    Completed { task: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    pub level: Level,
    /// The chat has an error of its own, which is not the same as a notice of that level.
    pub is_error: bool,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compaction {
    pub is_done: bool,
    pub is_automatic: Option<bool>,
    pub tokens_before: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderSwitch {
    /// The prompt that it was asked with, until the daemon confirms it.
    pub pending: Option<String>,
    pub switched: Switched,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Switched {
    /// Shown before the daemon has done it.
    Asked {
        from_provider: String,
        to_provider: String,
        from_model: Option<String>,
        to_model: Option<String>,
    },
    Done(AgentTimelineItemPayloadProviderSwitch),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plugin {
    pub plugin_id: String,
    pub item_id: String,
    pub kind: String,
    pub version: Number,
    pub data: Value,
}

impl ProviderSwitch {
    #[must_use]
    pub fn providers(&self) -> (&str, &str) {
        match &self.switched {
            Switched::Asked {
                from_provider,
                to_provider,
                ..
            } => (from_provider, to_provider),
            Switched::Done(done) => (&done.from_provider, &done.to_provider),
        }
    }
}

impl Row {
    /// A prompt that this client sends under an ID of its own.
    #[must_use]
    pub fn sent(client_id: &str, draft: &Draft, time: Time) -> Self {
        // Pictures that the daemon has already look the same as those it tells of later.
        let mut images: Vec<_> = draft.pictures.iter().cloned().map(Image::Own).collect();
        let mut attachments = vec![];
        for attachment in &draft.attachments {
            match attachment {
                AgentAttachment::UploadedFile(file) if file.role.is_some() => {
                    images.push(Image::Uploaded(UploadedImage {
                        id: file.id.clone(),
                        file_name: file.file_name.clone(),
                        mime_type: file.mime_type.clone(),
                        size: file.size,
                        path: file.path.clone(),
                    }));
                }
                other => attachments.push(other.clone()),
            }
        }
        let prompt = Prompt {
            text: draft.text.clone(),
            client_id: Some(client_id.into()),
            message_id: None,
            images,
            attachments,
        };
        Self::new(client_id.into(), time, None, Content::Prompt(prompt))
    }

    /// The switch to another provider that goes with a prompt, shown before the daemon did it.
    #[must_use]
    pub fn asked_switch(client_id: &str, switched: Switched, time: Time) -> Self {
        let id = format!("provider_switch:pending:{client_id}");
        let pending = Some(client_id.into());
        let switch = ProviderSwitch { pending, switched };
        Self::new(id, time, None, Content::ProviderSwitch(Box::new(switch)))
    }

    pub(super) fn new(
        id: String,
        time: Time,
        position: Option<&Position>,
        content: Content,
    ) -> Self {
        Self {
            id,
            position: position.cloned(),
            turn: None,
            time,
            metrics: vec![],
            content,
        }
    }

    pub(super) fn position_in(&self, epoch: &str) -> Option<&Position> {
        self.position.as_ref().filter(|at| *at.epoch == *epoch)
    }

    pub(super) fn advance(&mut self, to: Option<&Position>) {
        self.position = advanced(self.position.as_ref(), to);
    }

    /// A prompt that this client sent and the daemon has not told of yet.
    pub(super) fn is_unconfirmed(&self) -> bool {
        self.prompt().is_some_and(|prompt| {
            prompt.client_id.is_some() && prompt.message_id.is_none() && self.position.is_none()
        })
    }

    pub(super) fn prompt(&self) -> Option<&Prompt> {
        match &self.content {
            Content::Prompt(prompt) => Some(prompt),
            _ => None,
        }
    }

    pub(super) fn reply(&self) -> Option<&Reply> {
        match &self.content {
            Content::Reply(reply) => Some(reply),
            _ => None,
        }
    }

    pub(super) fn thought(&self) -> Option<&Thought> {
        match &self.content {
            Content::Thought(thought) => Some(thought),
            _ => None,
        }
    }

    pub(super) fn tool_call(&self) -> Option<&ToolCall> {
        match &self.content {
            Content::ToolCall(call) => Some(call),
            _ => None,
        }
    }

    /// Whether both are the same tool call or the same row of a plugin.
    pub(super) fn is_same_thing(&self, other: &Self) -> bool {
        match (&self.content, &other.content) {
            (_, Content::ToolCall(call)) => self.is_call(&call.call_id, other.turn.as_deref()),
            (Content::Plugin(own), Content::Plugin(other)) => {
                own.plugin_id == other.plugin_id && own.item_id == other.item_id
            }
            _ => false,
        }
    }

    pub(super) fn is_call(&self, call_id: &str, turn: Option<&str>) -> bool {
        self.tool_call()
            .is_some_and(|call| call.call_id == call_id && self.turn.as_deref() == turn)
    }
}

/// The position of a row after an update: still where it started, now with the later number.
pub(super) fn advanced(from: Option<&Position>, to: Option<&Position>) -> Option<Position> {
    match (from, to) {
        (Some(from), Some(to)) if from.epoch == to.epoch => Some(Position {
            start: from.start.min(to.start),
            ..to.clone()
        }),
        (from, to) => to.or(from).cloned(),
    }
}

/// Reads and writes text that is shared.
pub(crate) mod shared_text {
    use super::*;

    pub fn serialize<S: Serializer>(text: &Arc<str>, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(text)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<str>, D::Error> {
        String::deserialize(from).map(Into::into)
    }
}

impl Time {
    /// How long it is ago at another time, in milliseconds since 1970. Nothing if that is before.
    #[must_use]
    pub fn until(self, now: i64) -> Duration {
        let millis = now.saturating_sub(self.0);
        Duration::from_millis(millis.try_into().unwrap_or_default())
    }

    /// Reads a time as the daemon writes it, such as `2026-12-25T01:02:03.456Z`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (date, time) = text.split_once('T')?;
        let mut date = date.splitn(3, '-').map(|part| part.parse::<i64>().ok());
        let (year, month, day) = (date.next()??, date.next()??, date.next()??);
        let zone = time.find(['Z', '+', '-'])?;
        let (time, zone) = time.split_at(zone);
        let mut time = time.splitn(3, ':');
        let hours: i64 = time.next()?.parse().ok()?;
        let minutes: i64 = time.next()?.parse().ok()?;
        let seconds = time.next().unwrap_or("0");
        let (seconds, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
        let seconds: i64 = seconds.parse().ok()?;
        let millis: i64 = format!("{fraction:0<3}").get(..3)?.parse().ok()?;
        let offset = match zone.split_at(1) {
            ("Z", "") => 0,
            (sign, zone) => {
                let (hours, minutes) = zone.split_once(':')?;
                let minutes = hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?;
                if sign == "-" { -minutes } else { minutes }
            }
        };
        let minutes = days_since_1970(year, month, day) * 24 * 60 + hours * 60 + minutes - offset;
        Some(Self((minutes * 60 + seconds) * 1000 + millis))
    }
}

impl From<Duration> for Time {
    /// Takes the time since 1970.
    fn from(wall: Duration) -> Self {
        Self(i64::try_from(wall.as_millis()).unwrap_or(i64::MAX))
    }
}

impl fmt::Display for Time {
    /// As the daemon writes it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let (year, month, day) = date_of(self.0.div_euclid(DAY));
        let millis = self.0.rem_euclid(DAY);
        let (seconds, minutes) = (millis / 1000, millis / 60_000);
        write!(
            f,
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
            minutes / 60,
            minutes % 60,
            seconds % 60,
            millis % 1000
        )
    }
}

/// The opposite of [`days_since_1970`].
fn date_of(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let century = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day_of_year = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let year = year + century * 400 + i64::from(month >= 10);
    (year, (month + 2) % 12 + 1, day)
}

/// For the Gregorian calendar. Counts years from March, so that a leap day comes last.
fn days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    let year = if month > 2 { year } else { year - 1 };
    let century = year.div_euclid(400);
    let year_of_century = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_century = year_of_century * 365 + year_of_century / 4 - year_of_century / 100;
    century * 146_097 + day_of_century + day_of_year - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_as_the_daemon_writes_them() {
        let read = |text| Time::parse(text).map(|time| time.0);
        assert_eq!(read("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(read("2024-02-29T12:34:56.789Z"), Some(1_709_210_096_789));
        assert_eq!(
            read("2026-12-25T10:00:00+09:00"),
            read("2026-12-25T01:00:00Z")
        );
        assert_eq!(
            read("2025-12-31T21:15:00-03:45"),
            read("2026-01-01T01:00:00Z")
        );
        assert_eq!(read("2026-03-01T00:00:01Z"), Some(1_772_323_201_000));
        assert_eq!(read("yesterday"), None);
    }

    #[test]
    fn times_are_written_as_they_are_read() {
        for day in (-200_000..200_000).step_by(37) {
            let time = Time(day * 86_400_000 + 45_296_789);
            assert_eq!(Time::parse(&time.to_string()), Some(time));
        }
        let leap = "2024-02-29T12:34:56.789Z";
        assert_eq!(Time::parse(leap).unwrap().to_string(), leap);
    }
}
