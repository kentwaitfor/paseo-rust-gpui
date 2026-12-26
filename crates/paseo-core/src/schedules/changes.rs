//! Making, changing, pausing and resuming a schedule.

use super::{
    Cadence, Expiry, Isolation, Moment, NewAgent, Schedule, ScheduleError, ScheduleId, Status,
    Target, Zones,
};

/// A schedule that somebody asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub name: Option<String>,
    pub prompt: String,
    pub cadence: Cadence,
    pub target: Target,
    pub max_runs: Option<i64>,
    pub expires_at: Option<Expiry>,
    /// Whether it runs at once. If nothing is said, only the older kind of cadence does.
    pub run_on_create: Option<bool>,
}

/// New values for a schedule. What is `None` stays. `Some(None)` clears a value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Update {
    pub name: Option<Option<String>>,
    pub prompt: Option<String>,
    pub cadence: Option<Cadence>,
    pub new_agent: Option<NewAgentUpdate>,
    pub max_runs: Option<Option<i64>>,
    pub expires_at: Option<Option<Expiry>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewAgentUpdate {
    pub provider: Option<String>,
    pub cwd: Option<String>,
    pub model: Option<Option<String>>,
    pub mode: Option<Option<String>>,
    pub thinking: Option<Option<String>>,
    pub archive_on_finish: Option<bool>,
    pub isolation: Option<Isolation>,
}

/// A text without the space around it, or `None` if nothing is left.
fn filled(text: Option<&str>) -> Option<String> {
    let text = text.map(str::trim).filter(|text| !text.is_empty());
    text.map(str::to_owned)
}

fn prompt_of(text: &str) -> Result<String, ScheduleError> {
    filled(Some(text)).ok_or(ScheduleError::Prompt)
}

fn check_max_runs(value: Option<i64>) -> Result<Option<i64>, ScheduleError> {
    match value {
        Some(..=0) => Err(ScheduleError::MaxRuns),
        value => Ok(value),
    }
}

impl NewAgentUpdate {
    fn apply(self, config: &mut NewAgent) -> Result<(), ScheduleError> {
        if let Some(provider) = self.provider {
            let provider = filled(Some(&provider));
            config.provider = provider.ok_or(ScheduleError::Empty("provider"))?;
        }
        if let Some(cwd) = self.cwd {
            config.cwd = filled(Some(&cwd)).ok_or(ScheduleError::Empty("cwd"))?;
        }
        let choices = [
            (self.model, &mut config.model),
            (self.mode, &mut config.mode),
            (self.thinking, &mut config.thinking),
        ];
        for (new, old) in choices {
            if let Some(new) = new {
                *old = filled(new.as_deref());
            }
        }
        config.archive_on_finish = self.archive_on_finish.or(config.archive_on_finish);
        config.isolation = self.isolation.or(config.isolation);
        Ok(())
    }
}

impl Draft {
    /// Checks a draft before anything is looked up or saved for it.
    pub fn checked(mut self, zones: &dyn Zones) -> Result<Self, ScheduleError> {
        self.prompt = prompt_of(&self.prompt)?;
        self.cadence.check(zones)?;
        self.name = filled(self.name.as_deref());
        Ok(self)
    }

    fn first_run(
        &self,
        cadence: &Cadence,
        now: Moment,
        zones: &dyn Zones,
    ) -> Result<Moment, ScheduleError> {
        let at_once = matches!(cadence, Cadence::Every(_));
        if self.run_on_create.unwrap_or(at_once) {
            Ok(now)
        } else {
            cadence.next(now, zones)
        }
    }

    /// The schedule for a checked draft.
    pub fn create(
        self,
        id: ScheduleId,
        now: Moment,
        zones: &dyn Zones,
    ) -> Result<Schedule, ScheduleError> {
        Ok(Schedule {
            id,
            next_run_at: Some(self.first_run(&self.cadence, now, zones)?),
            max_runs: check_max_runs(self.max_runs)?,
            name: self.name,
            prompt: self.prompt,
            cadence: self.cadence,
            target: self.target,
            status: Status::Active,
            created_at: now,
            updated_at: now,
            last_run_at: None,
            paused_at: None,
            expires_at: self.expires_at,
            runs: Vec::new(),
        })
    }

    /// Gives a schedule the values of a checked draft with the same name and target. Its past runs
    /// and its age stay.
    pub fn renew(
        self,
        schedule: &Schedule,
        now: Moment,
        zones: &dyn Zones,
    ) -> Result<Schedule, ScheduleError> {
        let cadence = schedule.cadence.changed_to(self.cadence.clone());
        let next_run_at = Some(self.first_run(&cadence, now, zones)?);
        let mut target = self.target;
        // Somebody may have chosen this in the app, so it only changes if the draft names it.
        if let (Target::NewAgent(old), Target::NewAgent(new)) = (&schedule.target, &mut target) {
            new.archive_on_finish = new.archive_on_finish.or(old.archive_on_finish);
        }
        Ok(Schedule {
            name: self.name,
            prompt: self.prompt,
            cadence,
            target,
            status: Status::Active,
            paused_at: None,
            next_run_at,
            expires_at: self.expires_at,
            max_runs: check_max_runs(self.max_runs)?,
            updated_at: now,
            ..schedule.clone()
        })
    }
}

impl Schedule {
    fn not_completed(&self) -> Result<(), ScheduleError> {
        match self.status {
            Status::Completed => Err(ScheduleError::Completed(self.id.as_str().into())),
            Status::Active | Status::Paused => Ok(()),
        }
    }

    /// Pauses it. A paused schedule stays as it is.
    pub fn pause(&mut self, now: Moment) -> Result<(), ScheduleError> {
        self.not_completed()?;
        if self.status == Status::Active {
            self.status = Status::Paused;
            self.next_run_at = None;
            self.paused_at = Some(now);
            self.updated_at = now;
        }
        Ok(())
    }

    /// Lets it run again. An active schedule stays as it is.
    pub fn resume(&mut self, now: Moment, zones: &dyn Zones) -> Result<(), ScheduleError> {
        self.not_completed()?;
        if self.status == Status::Paused {
            self.next_run_at = Some(self.cadence.next(now, zones)?);
            self.status = Status::Active;
            self.paused_at = None;
            self.updated_at = now;
        }
        Ok(())
    }

    /// Ends it.
    pub fn complete(&mut self, now: Moment) {
        self.status = Status::Completed;
        self.next_run_at = None;
        self.paused_at = None;
        self.updated_at = now;
    }

    /// Checks that it can run now, because somebody asks for it.
    pub fn may_run(&self) -> Result<(), ScheduleError> {
        self.not_completed()
    }

    /// The schedule with new values.
    pub fn updated(
        &self,
        update: Update,
        now: Moment,
        zones: &dyn Zones,
    ) -> Result<Self, ScheduleError> {
        let mut new = self.clone();
        if let Some(prompt) = update.prompt {
            new.prompt = prompt_of(&prompt)?;
        }
        if let Some(name) = update.name {
            new.name = filled(name.as_deref());
        }
        if let Some(cadence) = update.cadence {
            new.cadence = self.cadence.changed_to(cadence);
            new.cadence.check(zones)?;
            new.next_run_at = match self.status {
                Status::Active => Some(new.cadence.next(now, zones)?),
                Status::Paused | Status::Completed => None,
            };
        }
        if let Some(changes) = update.new_agent {
            let Target::NewAgent(config) = &mut new.target else {
                return Err(ScheduleError::NotANewAgent);
            };
            changes.apply(config)?;
        }
        if let Some(max_runs) = update.max_runs {
            new.max_runs = check_max_runs(max_runs)?;
        }
        if let Some(expires_at) = update.expires_at {
            new.expires_at = expires_at;
        }
        new.updated_at = now;
        Ok(new)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{MINUTE, NOW, TwoZones, cron, later, schedule};
    use super::*;

    fn draft(cadence: Cadence) -> Draft {
        Draft {
            name: Some("  Daily ".into()),
            prompt: " Look around\n".into(),
            cadence,
            target: Target::Agent("agent".into()),
            max_runs: None,
            expires_at: None,
            run_on_create: None,
        }
    }

    fn create(draft: Draft) -> Result<Schedule, ScheduleError> {
        let id = ScheduleId::parse("a1")?;
        draft.checked(&TwoZones)?.create(id, NOW, &TwoZones)
    }

    #[test]
    fn only_the_older_cadence_runs_at_once() {
        let made = create(draft(Cadence::Every(MINUTE))).unwrap();
        assert_eq!(made.next_run_at, Some(NOW));
        let made = create(draft(cron("30 * * * *"))).unwrap();
        assert_eq!(made.next_run_at, Some(later(30)));
        assert_eq!(made.name.as_deref(), Some("Daily"));
        assert_eq!(made.prompt, "Look around");
        let mut at_once = draft(cron("30 * * * *"));
        at_once.run_on_create = Some(true);
        assert_eq!(create(at_once).unwrap().next_run_at, Some(NOW));
    }

    #[test]
    fn a_draft_needs_a_prompt_and_a_possible_limit() {
        let mut empty = draft(cron("* * * * *"));
        empty.prompt = " \n".into();
        assert_eq!(create(empty), Err(ScheduleError::Prompt));
        let mut never = draft(cron("* * * * *"));
        never.max_runs = Some(0);
        assert_eq!(create(never), Err(ScheduleError::MaxRuns));
    }

    #[test]
    fn a_renewed_schedule_keeps_its_zone_its_age_and_its_runs() {
        let mut old = schedule();
        old.cadence = Cadence::Cron {
            expression: "0 9 * * *".into(),
            zone: Some("Ahead".into()),
        };
        old.pause(later(1)).unwrap();
        old.begin_by_hand("run", later(2));
        let draft = draft(cron("0 10 * * *")).checked(&TwoZones).unwrap();
        let new = draft.renew(&old, later(3), &TwoZones).unwrap();
        // Ten o'clock is two hours earlier in UTC.
        assert_eq!(new.next_run_at, Some(later(8 * 60)));
        assert_eq!((new.status, new.paused_at), (Status::Active, None));
        assert_eq!((new.created_at, new.runs.len()), (NOW, 1));
    }

    #[test]
    fn a_pause_stops_the_clock_and_an_end_is_final() {
        let mut schedule = schedule();
        schedule.pause(later(1)).unwrap();
        assert_eq!(schedule.next_run_at, None);
        assert_eq!(schedule.paused_at, Some(later(1)));
        schedule.pause(later(2)).unwrap();
        assert_eq!(schedule.updated_at, later(1));
        schedule.resume(later(3), &TwoZones).unwrap();
        assert_eq!(schedule.next_run_at, Some(later(8)));
        schedule.complete(later(4));
        let error = schedule.resume(later(5), &TwoZones).unwrap_err();
        assert_eq!(error.to_string(), "Schedule a1 is already completed");
    }

    #[test]
    fn an_update_changes_only_what_it_names() {
        let old = schedule();
        let update = |update| old.updated(update, later(2), &TwoZones);
        let cadence = Some(cron("0 * * * *"));
        let new = update(Update {
            cadence,
            name: Some(Some(" New ".into())),
            max_runs: Some(Some(3)),
            ..Update::default()
        });
        let new = new.unwrap();
        assert_eq!(new.next_run_at, Some(later(60)));
        assert_eq!((new.name.as_deref(), new.max_runs), (Some("New"), Some(3)));
        assert_eq!(new.prompt, old.prompt);
        let wrong = update(Update {
            new_agent: Some(NewAgentUpdate::default()),
            ..Update::default()
        });
        assert_eq!(wrong, Err(ScheduleError::NotANewAgent));
    }

    #[test]
    fn an_empty_choice_of_an_agent_is_cleared() {
        let mut config = NewAgent {
            provider: "mock".into(),
            cwd: "/top".into(),
            mode: Some("plan".into()),
            model: Some("large".into()),
            thinking: None,
            archive_on_finish: Some(false),
            isolation: None,
            title: None,
            provider_options: None,
            feature_values: None,
            system_prompt: None,
            mcp_servers: None,
        };
        let changes = NewAgentUpdate {
            mode: Some(None),
            model: Some(Some("  ".into())),
            thinking: Some(Some("high".into())),
            ..NewAgentUpdate::default()
        };
        changes.apply(&mut config).unwrap();
        assert_eq!((&config.mode, &config.model), (&None, &None));
        assert_eq!(config.thinking.as_deref(), Some("high"));
        assert_eq!(config.archive_on_finish, Some(false));
        let nowhere = NewAgentUpdate {
            cwd: Some(" ".into()),
            ..NewAgentUpdate::default()
        };
        let error = nowhere.apply(&mut config).unwrap_err();
        assert_eq!(error.to_string(), "cwd cannot be empty");
    }
}
