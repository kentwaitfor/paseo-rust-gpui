//! The runs of a schedule: when one is due, how it ends, and what a restart of the daemon does.

use super::{Moment, Run, RunStatus, Schedule, ScheduleError, Status, Target, Zones};

/// Whether a schedule has something to do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// It is not its time.
    Wait,
    /// Its end has come.
    End,
    Run,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Succeeded {
        agent: Option<String>,
        output: Option<String>,
    },
    Failed(String),
    /// The agent or the folder of the schedule is gone, so it can never run again.
    TargetGone(String),
}

/// A run that has ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub run: String,
    pub outcome: Outcome,
    /// Whether somebody started it by hand. Such a run changes nothing about the coming ones.
    pub by_hand: bool,
}

/// The workspace of a run that the daemon's end interrupted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interrupted {
    pub run: String,
    pub workspace: String,
}

fn new_run(id: &str, scheduled_for: Moment, now: Moment) -> Run {
    Run {
        id: id.into(),
        scheduled_for,
        started_at: now,
        ended_at: None,
        status: RunStatus::Running,
        agent: None,
        workspace: None,
        output: None,
        error: None,
    }
}

impl Schedule {
    fn ended_runs(&self) -> i64 {
        let ended = |run: &&Run| run.status != RunStatus::Running;
        i64::try_from(self.runs.iter().filter(ended).count()).unwrap_or(i64::MAX)
    }

    /// Whether its time or its number of runs is used up.
    fn is_used_up(&self, now: Moment) -> bool {
        let expiry = self.expires_at.as_ref().and_then(|expiry| expiry.at);
        expiry.is_some_and(|expiry| expiry <= now)
            || self.max_runs.is_some_and(|max| self.ended_runs() >= max)
    }

    /// What it has to do now.
    pub fn claim(&self, now: Moment) -> Claim {
        match self.next_run_at.filter(|_| self.status == Status::Active) {
            None => Claim::Wait,
            Some(_) if self.is_used_up(now) => Claim::End,
            Some(next) if next > now => Claim::Wait,
            Some(_) => Claim::Run,
        }
    }

    /// Begins the run that is due, and plans the next one. Returns whether one was due.
    pub fn begin_due(
        &mut self,
        run: &str,
        now: Moment,
        zones: &dyn Zones,
    ) -> Result<bool, ScheduleError> {
        let Some(due) = self.next_run_at.filter(|_| self.claim(now) == Claim::Run) else {
            return Ok(false);
        };
        let is_last = self
            .max_runs
            .is_some_and(|max| self.ended_runs() + 1 >= max);
        self.next_run_at = if is_last {
            None
        } else {
            let next = self.cadence.next(due, zones)?;
            Some(self.cadence.coming(next, now, zones)?)
        };
        self.updated_at = now;
        self.runs.push(new_run(run, due, now));
        Ok(true)
    }

    /// Begins a run because somebody asked for it.
    pub fn begin_by_hand(&mut self, run: &str, now: Moment) {
        self.updated_at = now;
        self.runs.push(new_run(run, now, now));
    }

    /// Notes where a run takes place.
    pub fn place(&mut self, run: &str, workspace: &str, agent: Option<&str>, now: Moment) {
        self.updated_at = now;
        for placed in &mut self.runs {
            if placed.id == run && placed.status == RunStatus::Running {
                placed.workspace = Some(workspace.into());
                placed.agent = agent.map(str::to_owned);
            }
        }
    }

    /// The run after one, if there is one. After the last run there is none, until somebody raises
    /// the limit during it.
    fn after(
        &self,
        last: Option<Moment>,
        now: Moment,
        zones: &dyn Zones,
    ) -> Result<Option<Moment>, ScheduleError> {
        let planned = match (self.next_run_at, last) {
            (Some(next), _) => next,
            (None, Some(last)) => self.cadence.next(last, zones)?,
            (None, None) => return Ok(None),
        };
        self.cadence.coming(planned, now, zones).map(Some)
    }

    /// Notes how a run ended.
    pub fn finish(
        &mut self,
        finished: Finished,
        now: Moment,
        zones: &dyn Zones,
    ) -> Result<(), ScheduleError> {
        let Finished {
            run: id,
            outcome,
            by_hand,
        } = finished;
        let is_gone = matches!(outcome, Outcome::TargetGone(_));
        let mut last = None;
        if let Some(run) = self.runs.iter_mut().find(|run| run.id == id) {
            last = Some(run.scheduled_for);
            run.ended_at = Some(now);
            match outcome {
                Outcome::Succeeded { agent, output } => {
                    run.status = RunStatus::Succeeded;
                    run.agent = agent.or(run.agent.take());
                    run.output = output;
                }
                Outcome::Failed(error) | Outcome::TargetGone(error) => {
                    run.status = RunStatus::Failed;
                    run.error = Some(error);
                }
            }
        }
        self.last_run_at = Some(now);
        self.updated_at = now;
        if is_gone {
            self.complete(now);
        } else if self.status == Status::Completed || by_hand {
            // It ended during the run, or the run was an extra one.
        } else if self.is_used_up(now) {
            self.complete(now);
        } else if self.status == Status::Paused {
            self.next_run_at = None;
        } else {
            self.next_run_at = self.after(last, now, zones)?;
        }
        Ok(())
    }

    /// What the agent of a heartbeat gets to read.
    pub fn message(&self, run: &str) -> String {
        let name = self.name.as_ref().map(|name| format!(" \"{name}\""));
        let (name, id) = (name.unwrap_or_default(), self.id.as_str());
        let prompt = &self.prompt;
        format!("Schedule{name} fired (id={id}, run={run}).\n{prompt}")
    }

    /// Whether the workspace of a run goes away after it. A workspace in which no agent started
    /// always does.
    pub fn archives_after(&self, agent: Option<&str>) -> bool {
        match &self.target {
            Target::Agent(_) => false,
            Target::NewAgent(config) => agent.is_none() || config.archive_on_finish.unwrap_or(true),
        }
    }

    /// Brings it up to date after the daemon was off. Returns whether anything changed, and the
    /// workspace that an interrupted run leaves behind.
    pub fn recover(
        &mut self,
        now: Moment,
        zones: &dyn Zones,
    ) -> Result<(bool, Option<Interrupted>), ScheduleError> {
        let mut left = None;
        let running = |run: &Run| run.status == RunStatus::Running;
        let interrupted = self.runs.iter().position(running);
        if let Some(index) = interrupted {
            let archives = self.archives_after(self.runs[index].agent.as_deref());
            let run = &mut self.runs[index];
            run.status = RunStatus::Failed;
            run.ended_at = Some(now);
            run.error = Some("Daemon restarted before the scheduled run completed".into());
            left = run
                .workspace
                .clone()
                .filter(|_| archives)
                .map(|workspace| Interrupted {
                    run: run.id.clone(),
                    workspace,
                });
        }
        let is_active = self.status == Status::Active;
        if (is_active || interrupted.is_some()) && self.is_used_up(now) {
            self.complete(now);
            return Ok((true, left));
        }
        let mut changed = interrupted.is_some();
        if is_active {
            let last = self.runs.last().map(|run| run.scheduled_for);
            let next = self.after(last, now, zones)?;
            if next.is_some() && next != self.next_run_at {
                self.next_run_at = next;
                changed = true;
            }
        }
        if changed {
            self.updated_at = now;
        }
        Ok((changed, left))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{NOW, TwoZones, later, schedule};
    use super::super::{Expiry, NewAgent};
    use super::*;

    fn ended(run: &str, outcome: Outcome) -> Finished {
        Finished {
            run: run.into(),
            outcome,
            by_hand: false,
        }
    }

    fn fine() -> Outcome {
        Outcome::Succeeded {
            agent: Some("agent".into()),
            output: Some("Done".into()),
        }
    }

    fn started(schedule: &mut Schedule, run: &str, minutes: i64) -> bool {
        schedule.begin_due(run, later(minutes), &TwoZones).unwrap()
    }

    fn finish(schedule: &mut Schedule, finished: Finished, minutes: i64) {
        schedule
            .finish(finished, later(minutes), &TwoZones)
            .unwrap();
    }

    fn for_new_agents(archive_on_finish: Option<bool>) -> Target {
        Target::NewAgent(Box::new(NewAgent {
            provider: "mock".into(),
            cwd: "/top".into(),
            mode: None,
            model: None,
            thinking: None,
            archive_on_finish,
            isolation: None,
            title: None,
            provider_options: None,
            feature_values: None,
            system_prompt: None,
            mcp_servers: None,
        }))
    }

    #[test]
    fn a_due_run_is_begun_once_and_the_next_one_planned() {
        let mut schedule = schedule();
        assert_eq!(schedule.claim(later(4)), Claim::Wait);
        assert!(!started(&mut schedule, "early", 4));
        assert_eq!(schedule.claim(later(5)), Claim::Run);
        assert!(started(&mut schedule, "one", 12));
        assert_eq!(schedule.runs[0].scheduled_for, later(5));
        assert_eq!(schedule.next_run_at, Some(later(15)));
        assert!(!started(&mut schedule, "again", 12));
        // The run took longer than the time until the next one.
        finish(&mut schedule, ended("one", fine()), 31);
        assert_eq!(schedule.next_run_at, Some(later(35)));
        assert_eq!(schedule.last_run_at, Some(later(31)));
        assert_eq!(schedule.runs[0].output.as_deref(), Some("Done"));
    }

    #[test]
    fn it_ends_with_its_last_run() {
        let mut schedule = schedule();
        schedule.max_runs = Some(1);
        assert!(started(&mut schedule, "one", 5));
        assert_eq!(schedule.next_run_at, None);
        assert_eq!(schedule.status, Status::Active);
        finish(&mut schedule, ended("one", fine()), 6);
        assert_eq!(schedule.status, Status::Completed);
    }

    #[test]
    fn a_limit_that_is_raised_during_the_last_run_plans_another() {
        let mut schedule = schedule();
        schedule.max_runs = Some(1);
        started(&mut schedule, "one", 5);
        schedule.max_runs = Some(2);
        finish(&mut schedule, ended("one", fine()), 6);
        assert_eq!(schedule.next_run_at, Some(later(10)));
    }

    #[test]
    fn it_ends_when_its_time_is_over() {
        let mut schedule = schedule();
        let at = |at| {
            Some(Expiry {
                text: "then".into(),
                at,
            })
        };
        schedule.expires_at = at(Some(later(3)));
        assert_eq!(schedule.claim(later(2)), Claim::Wait);
        assert_eq!(schedule.claim(later(3)), Claim::End);
        schedule.expires_at = at(None);
        assert_eq!(schedule.claim(later(3)), Claim::Wait);
    }

    #[test]
    fn a_run_by_hand_changes_nothing_about_the_next() {
        let mut schedule = schedule();
        schedule.max_runs = Some(1);
        schedule.begin_by_hand("extra", later(1));
        let finished = Finished {
            by_hand: true,
            ..ended("extra", Outcome::Failed("No".into()))
        };
        finish(&mut schedule, finished, 2);
        assert_eq!(schedule.next_run_at, Some(later(5)));
        assert_eq!(schedule.status, Status::Active);
        assert_eq!(schedule.runs[0].error.as_deref(), Some("No"));
    }

    #[test]
    fn it_ends_if_its_target_is_gone_and_stays_paused_if_it_was_paused() {
        let mut schedule = schedule();
        started(&mut schedule, "one", 5);
        let mut paused = schedule.clone();
        let gone = Outcome::TargetGone("Agent agent is archived".into());
        finish(&mut schedule, ended("one", gone), 6);
        assert_eq!(schedule.status, Status::Completed);
        paused.pause(later(6)).unwrap();
        finish(&mut paused, ended("one", fine()), 7);
        assert_eq!((paused.status, paused.next_run_at), (Status::Paused, None));
    }

    #[test]
    fn a_restart_fails_the_run_that_it_interrupted() {
        let mut schedule = schedule();
        schedule.target = for_new_agents(None);
        started(&mut schedule, "one", 5);
        schedule.place("one", "workspace", Some("agent"), later(5));
        let (changed, left) = schedule.recover(later(33), &TwoZones).unwrap();
        assert!(changed);
        let workspace = left.map(|left| left.workspace);
        assert_eq!(workspace.as_deref(), Some("workspace"));
        assert_eq!(schedule.runs[0].status, RunStatus::Failed);
        assert_eq!(schedule.next_run_at, Some(later(35)));
        // A second start finds nothing to do.
        let again = schedule.recover(later(34), &TwoZones).unwrap();
        assert_eq!(again, (false, None));
    }

    #[test]
    fn a_workspace_stays_only_if_somebody_wants_it_and_its_agent_started() {
        let mut schedule = schedule();
        assert!(!schedule.archives_after(None));
        schedule.target = for_new_agents(Some(false));
        assert!(!schedule.archives_after(Some("agent")));
        assert!(schedule.archives_after(None));
        schedule.target = for_new_agents(None);
        assert!(schedule.archives_after(Some("agent")));
    }

    #[test]
    fn a_paused_schedule_stays_paused_after_a_restart() {
        let mut schedule = schedule();
        schedule.pause(NOW).unwrap();
        let before = schedule.clone();
        assert_eq!(schedule.recover(later(99), &TwoZones), Ok((false, None)));
        assert_eq!(schedule, before);
    }

    #[test]
    fn a_heartbeat_says_where_it_comes_from() {
        let mut heartbeat = schedule();
        assert_eq!(
            heartbeat.message("r1"),
            "Schedule fired (id=a1, run=r1).\nLook around"
        );
        heartbeat.name = Some("Daily".into());
        assert_eq!(
            heartbeat.message("r1"),
            "Schedule \"Daily\" fired (id=a1, run=r1).\nLook around"
        );
    }
}
