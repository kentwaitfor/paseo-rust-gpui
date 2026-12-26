//! Schedules: prompts that go to an agent at set times, and what happens to a schedule when it
//! runs, pauses, changes or ends.
//!
//! A schedule either sends its prompt to an agent that is there already, which is called a
//! heartbeat, or it starts a new agent for each run.

use serde_json::{Map, Value};

mod changes;
mod cron;
mod identity;
mod runs;
pub mod words;

pub use changes::{Draft, NewAgentUpdate, Update};
pub use cron::{Cron, CronError};
pub use identity::same_name_and_target;
pub use runs::{Claim, Finished, Interrupted, Outcome};

/// A point in time, in milliseconds since January 1, 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment(pub i64);

/// How far the clocks of a time zone are ahead of UTC at a time: whole minutes, in milliseconds.
pub type Offsets = Box<dyn Fn(Moment) -> i64>;

/// The time zones that are known.
pub trait Zones {
    /// `None` if there is no zone with this name.
    fn offsets(&self, name: &str) -> Option<Offsets>;
}

/// The name of a schedule's file, without the ending. So it has only letters, digits, `_` and `-`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScheduleId(String);

impl ScheduleId {
    pub fn parse(id: &str) -> Result<Self, ScheduleError> {
        let fine = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
        if id.is_empty() || !id.bytes().all(fine) {
            return Err(ScheduleError::Id(Value::from(id).to_string()));
        }
        Ok(Self(id.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScheduleError {
    /// The id is already in quotes.
    #[error("Invalid schedule id: {0}")]
    Id(String),
    #[error("Schedule not found: {0}")]
    NotFound(String),
    #[error("Schedule {0} is already completed")]
    Completed(String),
    #[error("Schedule {0} is already running")]
    Running(String),
    #[error("Schedule prompt is required")]
    Prompt,
    #[error("{0} cannot be empty")]
    Empty(&'static str),
    #[error("maxRuns must be a positive integer")]
    MaxRuns,
    #[error("new-agent config updates are only valid for new-agent target schedules")]
    NotANewAgent,
    #[error(transparent)]
    Cron(#[from] CronError),
    #[error("Invalid cron time zone: {0}")]
    Zone(String),
    #[error("Unable to compute next run time for cron expression: {0}")]
    Never(String),
    #[error("Invalid time value")]
    TooLate,
    #[error("Invalid duration format: {0}. Use formats like: 5m, 30s, 1h, 2h30m")]
    Duration(String),
    #[error("{0} cannot be represented faithfully by five-field cron")]
    Unfaithful(String),
}

/// When a schedule runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cadence {
    /// Older apps make these. The next run is so many milliseconds after the last one.
    Every(i64),
    Cron {
        expression: String,
        zone: Option<String>,
    },
}

/// The last moment that JavaScript's `Date` knows.
const END_OF_TIME: i64 = 8_640_000_000_000_000;

impl Cadence {
    /// Checks a cadence that somebody enters now.
    pub fn check(&self, zones: &dyn Zones) -> Result<(), ScheduleError> {
        if let Self::Cron { expression, zone } = self {
            Cron::check_new(expression)?;
            if let Some(name) = zone {
                let known = zones.offsets(name).is_some();
                return known
                    .then_some(())
                    .ok_or_else(|| ScheduleError::Zone(name.clone()));
            }
        }
        Ok(())
    }

    /// The first run after a time.
    pub fn next(&self, after: Moment, zones: &dyn Zones) -> Result<Moment, ScheduleError> {
        match self {
            Self::Every(millis) => after.after(*millis),
            Self::Cron { expression, zone } => {
                let cron = Cron::parse(expression)?;
                let zone = zone.as_deref().filter(|zone| *zone != "UTC");
                let offsets = zone.map(|zone| {
                    let offsets = zones.offsets(zone);
                    offsets.ok_or_else(|| ScheduleError::Zone(zone.into()))
                });
                let next = cron.next(after, offsets.transpose()?.as_ref());
                next.ok_or_else(|| ScheduleError::Never(expression.clone()))
            }
        }
    }

    /// The first run that is still to come, if a run was planned for a time that may have passed.
    fn coming(
        &self,
        planned: Moment,
        now: Moment,
        zones: &dyn Zones,
    ) -> Result<Moment, ScheduleError> {
        if planned > now {
            return Ok(planned);
        }
        match self {
            // The runs stay in step with the planned one.
            Self::Every(millis) => {
                let missed = (now.0 - planned.0) / (*millis).max(1);
                Self::Every(missed.saturating_add(1).saturating_mul(*millis)).next(planned, zones)
            }
            Self::Cron { .. } => self.next(now, zones),
        }
    }

    /// The cadence after a change. A zone that the change does not name stays.
    fn changed_to(&self, new: Self) -> Self {
        match (self, new) {
            (
                Self::Cron {
                    zone: Some(zone), ..
                },
                Self::Cron {
                    expression,
                    zone: None,
                },
            ) => Self::Cron {
                expression,
                zone: Some(zone.clone()),
            },
            (_, new) => new,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Isolation {
    Local,
    Worktree,
}

/// What a schedule starts its agents with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NewAgent {
    pub provider: String,
    pub cwd: String,
    pub mode: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    /// Whether the workspace of a run is archived after it. Yes, if nothing is said.
    pub archive_on_finish: Option<bool>,
    pub isolation: Option<Isolation>,
    /// `Some(None)` is a title that was cleared on purpose.
    pub title: Option<Option<String>>,
    pub provider_options: Option<Map<String, Value>>,
    /// The older name of the provider's options.
    pub feature_values: Option<Map<String, Value>>,
    pub system_prompt: Option<String>,
    pub mcp_servers: Option<Map<String, Value>>,
}

/// Who gets the prompt.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// An agent that is there already.
    Agent(String),
    /// A new agent for each run.
    NewAgent(Box<NewAgent>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Active,
    Paused,
    /// It never runs again.
    Completed,
}

impl Moment {
    /// So many milliseconds later. The calendar has an end.
    pub fn after(self, millis: i64) -> Result<Self, ScheduleError> {
        let time = self.0.checked_add(millis);
        let time = time.filter(|time| *time <= END_OF_TIME);
        time.map(Self).ok_or(ScheduleError::TooLate)
    }
}

/// When a schedule ends. Clients can send any text, and a text that is no time never comes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expiry {
    pub text: String,
    pub at: Option<Moment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Running,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub scheduled_for: Moment,
    pub started_at: Moment,
    pub ended_at: Option<Moment>,
    pub status: RunStatus,
    pub agent: Option<String>,
    pub workspace: Option<String>,
    pub output: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    pub id: ScheduleId,
    pub name: Option<String>,
    pub prompt: String,
    pub cadence: Cadence,
    pub target: Target,
    pub status: Status,
    pub created_at: Moment,
    pub updated_at: Moment,
    /// `None` while it is paused, after its end, and during its last run.
    pub next_run_at: Option<Moment>,
    pub last_run_at: Option<Moment>,
    pub paused_at: Option<Moment>,
    pub expires_at: Option<Expiry>,
    pub max_runs: Option<i64>,
    pub runs: Vec<Run>,
}

impl Schedule {
    /// The agent that a heartbeat belongs to.
    pub fn agent(&self) -> Option<&str> {
        match &self.target {
            Target::Agent(agent) => Some(agent),
            Target::NewAgent(_) => None,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// January 1, 2026.
    pub const NOW: Moment = Moment(1_767_225_600_000);
    pub const MINUTE: i64 = 60_000;

    pub fn later(minutes: i64) -> Moment {
        Moment(NOW.0 + minutes * MINUTE)
    }

    /// `Ahead` is always two hours ahead of UTC. `Changing` is five hours behind, and from two
    /// hours after `NOW` only four.
    pub struct TwoZones;

    impl Zones for TwoZones {
        fn offsets(&self, name: &str) -> Option<Offsets> {
            match name {
                "Ahead" => Some(Box::new(|_| 120 * MINUTE)),
                "Changing" => Some(Box::new(|time| {
                    if time < later(120) {
                        -300 * MINUTE
                    } else {
                        -240 * MINUTE
                    }
                })),
                _ => None,
            }
        }
    }

    pub fn cron(expression: &str) -> Cadence {
        Cadence::Cron {
            expression: expression.into(),
            zone: None,
        }
    }

    pub fn schedule() -> Schedule {
        Schedule {
            id: ScheduleId::parse("a1").unwrap(),
            name: None,
            prompt: "Look around".into(),
            cadence: Cadence::Every(5 * MINUTE),
            target: Target::Agent("agent".into()),
            status: Status::Active,
            created_at: NOW,
            updated_at: NOW,
            next_run_at: Some(later(5)),
            last_run_at: None,
            paused_at: None,
            expires_at: None,
            max_runs: None,
            runs: Vec::new(),
        }
    }

    #[test]
    fn an_id_cannot_leave_the_folder_of_the_schedules() {
        assert!(ScheduleId::parse("a_B-9").is_ok());
        let said = |id| ScheduleId::parse(id).unwrap_err().to_string();
        assert_eq!(said("../x"), "Invalid schedule id: \"../x\"");
        assert_eq!(said(""), "Invalid schedule id: \"\"");
    }

    #[test]
    fn missed_runs_are_skipped_and_the_rhythm_stays() {
        let every = Cadence::Every(5 * MINUTE);
        let coming = |now| every.coming(later(5), now, &TwoZones).unwrap();
        assert_eq!(coming(NOW), later(5));
        assert_eq!(coming(later(5)), later(10));
        assert_eq!(coming(later(23)), later(25));
        let hourly = cron("0 * * * *");
        let coming = hourly.coming(later(60), later(150), &TwoZones);
        assert_eq!(coming, Ok(later(180)));
    }

    #[test]
    fn a_cadence_needs_a_known_zone() {
        let zone = Some("Nowhere".to_owned());
        let expression = "0 9 * * *".to_owned();
        let cadence = Cadence::Cron { expression, zone };
        let error = Err(ScheduleError::Zone("Nowhere".into()));
        assert_eq!(cadence.check(&TwoZones), error);
        assert_eq!(cadence.next(NOW, &TwoZones).map(drop), error);
    }

    #[test]
    fn a_rhythm_that_leaves_the_calendar_has_no_next_run() {
        let next = Cadence::Every(i64::MAX).next(NOW, &TwoZones);
        assert_eq!(next, Err(ScheduleError::TooLate));
    }
}
