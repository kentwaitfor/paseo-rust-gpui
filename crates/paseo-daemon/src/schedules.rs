//! Sends the prompts of schedules to agents when their time comes.
//!
//! Every change is saved before it counts. What a run needs of the daemon is behind [`Runner`], and it can only begin
//! once the whole daemon is there.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex as Lock, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use paseo_core::agents::letters::{Letter, Sender};
use paseo_core::agents::{Going, Heartbeat};
use paseo_core::schedules::{
    Claim, Draft, Finished, Interrupted, Moment, NewAgent, Outcome, Run, Schedule, ScheduleError,
    ScheduleId, Status, Target, Update, same_name_and_target,
};
use tokio::sync::{Mutex, watch};
use tokio::time::{MissedTickBehavior, interval};
use uuid::Uuid;

use self::clock::{Clocks, now, written};
use self::files::Files;

pub mod clock;
mod files;
pub mod form;

const BETWEEN: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error(transparent)]
    Rule(#[from] ScheduleError),
    #[error(transparent)]
    Disk(#[from] io::Error),
    #[error("Schedule service stopped before dispatch")]
    Stopped,
    #[error("Background work is no longer available to stop")]
    Over,
}

/// The agents, before the rest of the daemon is there.
pub trait Audience: Send + Sync + 'static {
    /// Whether the agent is there and not archived.
    fn is_active(&self, agent: String) -> BoxFuture<'static, bool>;

    /// These are all heartbeats of the agent now.
    fn show(&self, agent: String, all: Vec<Going>) -> BoxFuture<'static, ()>;
}

/// Where a new agent works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub workspace: String,
    pub cwd: String,
}

/// An agent that a schedule starts.
#[derive(Debug, Clone, PartialEq)]
pub struct Newcomer {
    pub config: NewAgent,
    pub prompt: String,
    pub place: Place,
    pub schedule: ScheduleId,
    pub run: String,
}

/// Why a heartbeat did not work out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    Failed(String),
    /// The agent is gone for good.
    Gone(String),
}

/// What a run needs of the daemon. Texts are the last words of an agent.
pub trait Runner: Send + Sync + 'static {
    /// Sends the prompt of a heartbeat. Ends when the agent rests again.
    fn tell(
        &self,
        agent: String,
        letter: Letter,
    ) -> BoxFuture<'static, Result<Option<String>, Trouble>>;

    /// Makes a workspace for a new agent.
    fn place(&self, config: NewAgent, prompt: String) -> BoxFuture<'static, Result<Place, String>>;

    /// Makes an agent, which does nothing yet. Returns its id.
    fn create(&self, new: Newcomer) -> BoxFuture<'static, Result<String, String>>;

    /// Gives a new agent its prompt. Ends when the agent rests again.
    fn work(
        &self,
        agent: String,
        prompt: String,
    ) -> BoxFuture<'static, Result<Option<String>, String>>;

    fn put_away(&self, workspace: String) -> BoxFuture<'static, Result<(), String>>;
}

/// Whether runs can begin.
#[derive(Clone)]
enum Stage {
    Waiting,
    Ready(Arc<dyn Runner>),
    Stopped,
}

#[derive(Default)]
struct Desk {
    all: HashMap<ScheduleId, Schedule>,
    /// What a client shows to stop a heartbeat. It is a new one after a pause.
    tokens: HashMap<ScheduleId, String>,
}

pub struct Schedules {
    desk: Mutex<Desk>,
    /// Those with a run now. The saved runs cannot say that, because a crash leaves them as they are.
    busy: Lock<HashSet<ScheduleId>>,
    /// Workspaces of runs that the end of an earlier daemon interrupted.
    left: Lock<Vec<Interrupted>>,
    audience: Arc<dyn Audience>,
    files: Files,
    stage: watch::Sender<Stage>,
}

/// As long as this is there, no other run of the schedule begins.
struct Turn<'a> {
    schedules: &'a Schedules,
    id: ScheduleId,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        locked(&self.schedules.busy).remove(&self.id);
    }
}

fn locked<T>(lock: &Lock<T>) -> MutexGuard<'_, T> {
    // Every change is a single step, so what is inside is whole after a panic.
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Schedules {
    /// Goes on with what an earlier daemon left. The agents have to be there already.
    pub async fn load(home: &Path, audience: Arc<dyn Audience>) -> io::Result<Arc<Self>> {
        let files = Files::new(home);
        let mut desk = Desk::default();
        let mut left = vec![];
        for mut schedule in files.read()? {
            let (changed, interrupted) = recovered(&mut schedule, &*audience).await;
            if changed {
                files.write(&schedule)?;
            }
            left.extend(interrupted);
            desk.all.insert(schedule.id.clone(), schedule);
        }
        let this = Arc::new(Self {
            desk: Mutex::new(desk),
            busy: Lock::default(),
            left: Lock::new(left),
            audience,
            files,
            stage: watch::Sender::new(Stage::Waiting),
        });
        let mut desk = this.desk.lock().await;
        let agents = desk.all.values().filter_map(Schedule::agent);
        let agents: HashSet<_> = agents.map(str::to_owned).collect();
        for agent in agents {
            this.show(&mut desk, &agent).await;
        }
        drop(desk);
        Ok(this)
    }

    /// Runs begin from now on.
    pub async fn start(self: &Arc<Self>, runner: Arc<dyn Runner>) {
        let left = std::mem::take(&mut *locked(&self.left));
        for Interrupted { run, workspace } in left {
            if let Err(error) = runner.put_away(workspace.clone()).await {
                tracing::warn!(
                    error,
                    workspace,
                    run,
                    "the workspace of an interrupted run was not archived"
                );
            }
        }
        let is_first = self.stage.send_if_modified(|stage| {
            let is_first = matches!(stage, Stage::Waiting);
            if is_first {
                *stage = Stage::Ready(Arc::clone(&runner));
            }
            is_first
        });
        if is_first {
            tokio::spawn(Arc::clone(self).tick(runner));
        }
    }

    /// No other run begins.
    pub fn stop(&self) {
        self.stage.send_replace(Stage::Stopped);
    }

    async fn tick(self: Arc<Self>, runner: Arc<dyn Runner>) {
        let mut stage = self.stage.subscribe();
        let mut ticks = interval(BETWEEN);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        ticks.tick().await;
        loop {
            tokio::select! {
                _ = ticks.tick() => {}
                // `self` keeps the sender.
                _ = stage.wait_for(|stage| matches!(stage, Stage::Stopped)) => return,
            }
            let (this, runner) = (Arc::clone(&self), Arc::clone(&runner));
            tokio::spawn(async move { this.look(&runner, now()).await });
        }
    }

    /// Runs what is due, one after the other. The next look does not wait for that, and takes the rest.
    async fn look(&self, runner: &Arc<dyn Runner>, now: Moment) {
        for schedule in self.list().await {
            let id = schedule.id;
            let claim = {
                let desk = self.desk.lock().await;
                desk.all.get(&id).map_or(Claim::Wait, |one| one.claim(now))
            };
            let done = match claim {
                Claim::Wait => continue,
                Claim::End => self.end(&id, now).await,
                Claim::Run => {
                    let Some(turn) = self.turn(&id) else { continue };
                    self.run_due(runner, turn, now).await
                }
            };
            if let Err(error) = done {
                tracing::error!(%error, schedule = id.as_str(), "a schedule did not run");
            }
        }
    }

    fn turn(&self, id: &ScheduleId) -> Option<Turn<'_>> {
        let is_free = locked(&self.busy).insert(id.clone());
        is_free.then(|| Turn {
            schedules: self,
            id: id.clone(),
        })
    }

    async fn end(&self, id: &ScheduleId, now: Moment) -> Result<(), Failure> {
        // A run decides about its schedule itself.
        let Some(_turn) = self.turn(id) else {
            return Ok(());
        };
        let end = |schedule: &mut Schedule| {
            let ends = schedule.claim(now) == Claim::End;
            if ends {
                schedule.complete(now);
            }
            Ok(ends)
        };
        self.change(id, end).await.map(drop)
    }

    async fn run_due(
        &self,
        runner: &Arc<dyn Runner>,
        turn: Turn<'_>,
        now: Moment,
    ) -> Result<(), Failure> {
        let run = Uuid::new_v4().to_string();
        let mut begins = false;
        let begin = |schedule: &mut Schedule| {
            begins = schedule.begin_due(&run, now, &Clocks)?;
            Ok(begins)
        };
        let schedule = self.change(&turn.id, begin).await?;
        if begins {
            self.perform(runner, &schedule, run, false).await?;
        }
        Ok(())
    }

    /// Runs a schedule now, because somebody asks for it. Ends with the run.
    pub async fn run_once(&self, id: &str) -> Result<Schedule, Failure> {
        let mut stage = self.stage.subscribe();
        let ready = stage.wait_for(|stage| !matches!(stage, Stage::Waiting));
        let runner = match ready.await.as_deref() {
            Ok(Stage::Ready(runner)) => Arc::clone(runner),
            _ => return Err(Failure::Stopped),
        };
        self.inspect(id).await?.may_run()?;
        let id = ScheduleId::parse(id)?;
        let running = || ScheduleError::Running(id.as_str().into());
        let _turn = self.turn(&id).ok_or_else(running)?;
        let run = Uuid::new_v4().to_string();
        let begin = |schedule: &mut Schedule| {
            schedule.begin_by_hand(&run, now());
            Ok(true)
        };
        let schedule = self.change(&id, begin).await?;
        self.perform(&runner, &schedule, run, true).await?;
        self.inspect(id.as_str()).await
    }

    /// Does a run that has begun, and notes how it ended.
    async fn perform(
        &self,
        runner: &Arc<dyn Runner>,
        schedule: &Schedule,
        run: String,
        by_hand: bool,
    ) -> Result<(), Failure> {
        let outcome = match &schedule.target {
            Target::Agent(agent) => {
                let letter = Letter {
                    id: Uuid::new_v4().to_string(),
                    sender: Some(Sender::Schedule),
                    text: schedule.message(&run),
                };
                let output = |text: Option<String>| text.map(|text| text.trim().to_owned());
                match runner.tell(agent.clone(), letter).await {
                    Ok(text) => Outcome::Succeeded {
                        agent: Some(agent.clone()),
                        output: output(text).filter(|text| !text.is_empty()),
                    },
                    Err(Trouble::Failed(error)) => Outcome::Failed(error),
                    Err(Trouble::Gone(error)) => Outcome::TargetGone(error),
                }
            }
            Target::NewAgent(config) => self.start_agent(runner, schedule, config, &run).await,
        };
        let finished = Finished {
            run,
            outcome,
            by_hand,
        };
        let finish = |schedule: &mut Schedule| {
            schedule.finish(finished, now(), &Clocks)?;
            Ok(true)
        };
        match self.change(&schedule.id, finish).await {
            // Somebody deleted it during the run.
            Err(Failure::Rule(ScheduleError::NotFound(_))) => Ok(()),
            done => done.map(drop),
        }
    }

    async fn start_agent(
        &self,
        runner: &Arc<dyn Runner>,
        schedule: &Schedule,
        config: &NewAgent,
        run: &str,
    ) -> Outcome {
        let cwd = &config.cwd;
        match tokio::fs::metadata(cwd).await {
            Ok(found) if found.is_dir() => {}
            Ok(_) => {
                return Outcome::TargetGone(format!("Working directory {cwd} is not a directory"));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Outcome::TargetGone(format!("Working directory {cwd} no longer exists"));
            }
            Err(error) => return Outcome::Failed(error.to_string()),
        }
        let placed = runner.place(config.clone(), schedule.prompt.clone());
        let place = match placed.await {
            Ok(place) => place,
            Err(error) => return Outcome::Failed(error),
        };
        let mut agent = None;
        let worked = self.work(runner, schedule, config, run, &place, &mut agent);
        let outcome = match worked.await {
            Ok(output) => Outcome::Succeeded {
                agent: agent.clone(),
                output,
            },
            Err(error) => Outcome::Failed(error),
        };
        if schedule.archives_after(agent.as_deref()) {
            let workspace = place.workspace;
            if let Err(error) = runner.put_away(workspace.clone()).await {
                tracing::warn!(
                    error,
                    workspace,
                    run,
                    "the workspace of a scheduled run was not archived"
                );
            }
        }
        outcome
    }

    async fn work(
        &self,
        runner: &Arc<dyn Runner>,
        schedule: &Schedule,
        config: &NewAgent,
        run: &str,
        place: &Place,
        agent: &mut Option<String>,
    ) -> Result<Option<String>, String> {
        let note = async |agent: Option<&str>| {
            let note = |schedule: &mut Schedule| {
                schedule.place(run, &place.workspace, agent, now());
                Ok(true)
            };
            let noted = self.change(&schedule.id, note).await;
            noted.map(drop).map_err(|error| error.to_string())
        };
        note(None).await?;
        let new = Newcomer {
            config: config.clone(),
            prompt: schedule.prompt.clone(),
            place: place.clone(),
            schedule: schedule.id.clone(),
            run: run.to_owned(),
        };
        let id = agent.insert(runner.create(new).await?);
        note(Some(id)).await?;
        runner.work(id.clone(), schedule.prompt.clone()).await
    }

    pub async fn create(&self, draft: Draft) -> Result<Schedule, Failure> {
        let draft = draft.checked(&Clocks)?;
        let id = ScheduleId::parse(&hex(rand::random()))?;
        let schedule = draft.create(id, now(), &Clocks)?;
        let mut desk = self.desk.lock().await;
        self.save(&mut desk, schedule).await
    }

    /// Like `create`, but an agent that asks again for its schedule gets the one it has, with the new values.
    pub async fn create_or_renew(&self, draft: Draft) -> Result<Schedule, Failure> {
        let draft = draft.checked(&Clocks)?;
        let mut desk = self.desk.lock().await;
        let known = draft.name.as_deref().and_then(|name| {
            let same = |one: &&Schedule| same_name_and_target(one, name, &draft.target);
            let mut same: Vec<_> = desk.all.values().filter(same).collect();
            // One that also does the same after a run comes first.
            same.sort_by_key(|one| (one.target != draft.target, one.created_at, &one.id));
            same.first().copied().cloned()
        });
        let schedule = match known {
            Some(known) => draft.renew(&known, now(), &Clocks)?,
            None => draft.create(ScheduleId::parse(&hex(rand::random()))?, now(), &Clocks)?,
        };
        self.save(&mut desk, schedule).await
    }

    /// All schedules, the oldest first.
    pub async fn list(&self) -> Vec<Schedule> {
        let mut all: Vec<_> = self.desk.lock().await.all.values().cloned().collect();
        all.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        all
    }

    pub async fn inspect(&self, id: &str) -> Result<Schedule, Failure> {
        let id = ScheduleId::parse(id)?;
        let desk = self.desk.lock().await;
        let found = desk.all.get(&id).cloned();
        Ok(found.ok_or_else(|| not_found(&id))?)
    }

    /// The runs of a schedule, the oldest first.
    pub async fn runs(&self, id: &str) -> Result<Vec<Run>, Failure> {
        let mut runs = self.inspect(id).await?.runs;
        runs.sort_by_key(|run| run.started_at);
        Ok(runs)
    }

    pub async fn pause(&self, id: &str) -> Result<Schedule, Failure> {
        let id = ScheduleId::parse(id)?;
        let pause = |schedule: &mut Schedule| {
            let changes = schedule.status == Status::Active;
            schedule.pause(now()).map(|()| changes)
        };
        self.change(&id, pause).await
    }

    pub async fn resume(&self, id: &str) -> Result<Schedule, Failure> {
        let id = ScheduleId::parse(id)?;
        let resume = |schedule: &mut Schedule| {
            let changes = schedule.status == Status::Paused;
            schedule.resume(now(), &Clocks).map(|()| changes)
        };
        self.change(&id, resume).await
    }

    pub async fn update(&self, id: &str, update: Update) -> Result<Schedule, Failure> {
        let id = ScheduleId::parse(id)?;
        let update = |schedule: &mut Schedule| {
            *schedule = schedule.updated(update, now(), &Clocks)?;
            Ok(true)
        };
        self.change(&id, update).await
    }

    /// Nothing happens if there is no such schedule.
    pub async fn delete(&self, id: &str) -> Result<(), Failure> {
        let id = ScheduleId::parse(id)?;
        let mut desk = self.desk.lock().await;
        self.remove(&mut desk, &id).await
    }

    /// The user ends a heartbeat of an agent. `token` is from the agent's list.
    pub async fn stop_heartbeat(&self, agent: &str, id: &str, token: &str) -> Result<(), Failure> {
        let id = ScheduleId::parse(id).map_err(|_| Failure::Over)?;
        let mut desk = self.desk.lock().await;
        let heartbeat = desk.all.get(&id).filter(|one| {
            one.status == Status::Active
                && one.agent() == Some(agent)
                && desk.tokens.get(&id).is_some_and(|known| known == token)
        });
        if heartbeat.is_none() {
            return Err(Failure::Over);
        }
        self.remove(&mut desk, &id).await
    }

    /// The agent is archived, so its heartbeats end.
    pub async fn end_for(&self, agent: &str) {
        for schedule in self.list().await {
            if schedule.agent() != Some(agent) || schedule.status == Status::Completed {
                continue;
            }
            let end = |schedule: &mut Schedule| {
                let ends = schedule.status != Status::Completed;
                if ends {
                    schedule.complete(now());
                }
                Ok(ends)
            };
            if let Err(error) = self.change(&schedule.id, end).await {
                let schedule = schedule.id.as_str();
                tracing::warn!(%error, schedule, agent, "a heartbeat of an archived agent goes on");
            }
        }
    }

    /// `change` says whether it changed anything.
    async fn change(
        &self,
        id: &ScheduleId,
        change: impl FnOnce(&mut Schedule) -> Result<bool, ScheduleError>,
    ) -> Result<Schedule, Failure> {
        let mut desk = self.desk.lock().await;
        let mut schedule = desk.all.get(id).cloned().ok_or_else(|| not_found(id))?;
        match change(&mut schedule)? {
            true => self.save(&mut desk, schedule).await,
            false => Ok(schedule),
        }
    }

    async fn save(&self, desk: &mut Desk, schedule: Schedule) -> Result<Schedule, Failure> {
        self.files.write(&schedule)?;
        desk.all.insert(schedule.id.clone(), schedule.clone());
        if let Some(agent) = schedule.agent() {
            self.show(desk, agent).await;
        }
        Ok(schedule)
    }

    async fn remove(&self, desk: &mut Desk, id: &ScheduleId) -> Result<(), Failure> {
        self.files.delete(id)?;
        if let Some(schedule) = desk.all.remove(id)
            && let Some(agent) = schedule.agent()
        {
            self.show(desk, agent).await;
        }
        Ok(())
    }

    /// Shows the agent's heartbeats beside its other work.
    async fn show(&self, desk: &mut Desk, agent: &str) {
        let Desk { all, tokens } = desk;
        tokens.retain(|id, _| all.get(id).is_some_and(|one| one.status == Status::Active));
        let active = all.values().filter(|one| one.status == Status::Active);
        let mut own: Vec<_> = active.filter(|one| one.agent() == Some(agent)).collect();
        own.sort_by_key(|one| (one.created_at, &one.id));
        let own = own.into_iter().map(|one| {
            let new = || Uuid::new_v4().to_string();
            Going::from(Heartbeat {
                schedule: one.id.as_str().into(),
                name: one.name.clone(),
                since: written(one.created_at),
                token: tokens.entry(one.id.clone()).or_insert_with(new).clone(),
            })
        });
        let own = own.collect();
        self.audience.show(agent.to_owned(), own).await;
    }
}

/// Brings a schedule up to date after the daemon was off. A heartbeat of an agent that is gone or archived ends.
async fn recovered(
    schedule: &mut Schedule,
    audience: &dyn Audience,
) -> (bool, Option<Interrupted>) {
    let now = now();
    let recovered = schedule.recover(now, &Clocks);
    let (mut changed, left) = recovered.unwrap_or_else(|error| {
        tracing::error!(%error, schedule = schedule.id.as_str(), "a schedule stays as it was");
        (false, None)
    });
    if schedule.status != Status::Completed
        && let Some(agent) = schedule.agent()
        && !audience.is_active(agent.to_owned()).await
    {
        schedule.complete(now);
        changed = true;
    }
    (changed, left)
}

fn not_found(id: &ScheduleId) -> ScheduleError {
    ScheduleError::NotFound(id.as_str().into())
}

fn hex(bytes: [u8; 4]) -> String {
    format!("{:08x}", u32::from_be_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;
    use paseo_core::schedules::{Cadence, RunStatus};
    use tokio::sync::Notify;

    use super::*;
    use crate::adapters::files::TestFolder;

    const AGENT: &str = "00000000-0000-4000-8000-000000000001";

    /// Agents that do what a test says, and note what they hear.
    #[derive(Default)]
    struct Stage {
        /// Agents that are archived or deleted.
        gone: Lock<HashSet<String>>,
        shown: Lock<HashMap<String, Vec<Going>>>,
        heard: Lock<Vec<String>>,
        away: Lock<Vec<String>>,
        /// Agents work until this is told, if it is there.
        wait: Lock<Option<Arc<Notify>>>,
        trouble: Lock<Option<Trouble>>,
    }

    impl Audience for Stage {
        fn is_active(&self, agent: String) -> BoxFuture<'static, bool> {
            let active = !locked(&self.gone).contains(&agent);
            async move { active }.boxed()
        }

        fn show(&self, agent: String, all: Vec<Going>) -> BoxFuture<'static, ()> {
            locked(&self.shown).insert(agent, all);
            async {}.boxed()
        }
    }

    impl Stage {
        fn answer(&self, text: String) -> BoxFuture<'static, Result<Option<String>, Trouble>> {
            locked(&self.heard).push(text);
            let wait = locked(&self.wait).clone();
            let trouble = locked(&self.trouble).clone();
            async move {
                if let Some(wait) = wait {
                    wait.notified().await;
                }
                trouble.map_or(Ok(Some(" done ".into())), Err)
            }
            .boxed()
        }
    }

    impl Runner for Stage {
        fn tell(
            &self,
            _: String,
            letter: Letter,
        ) -> BoxFuture<'static, Result<Option<String>, Trouble>> {
            self.answer(letter.text)
        }

        fn place(&self, config: NewAgent, _: String) -> BoxFuture<'static, Result<Place, String>> {
            let place = Place {
                workspace: "w".into(),
                cwd: config.cwd,
            };
            async { Ok(place) }.boxed()
        }

        fn create(&self, new: Newcomer) -> BoxFuture<'static, Result<String, String>> {
            async move {
                match new.config.provider.as_str() {
                    "missing" => Err("no such provider".into()),
                    _ => Ok(AGENT.into()),
                }
            }
            .boxed()
        }

        fn work(
            &self,
            _: String,
            prompt: String,
        ) -> BoxFuture<'static, Result<Option<String>, String>> {
            let answer = self.answer(prompt);
            let text = |trouble| match trouble {
                Trouble::Failed(text) | Trouble::Gone(text) => text,
            };
            async move { answer.await.map_err(text) }.boxed()
        }

        fn put_away(&self, workspace: String) -> BoxFuture<'static, Result<(), String>> {
            locked(&self.away).push(workspace);
            async { Ok(()) }.boxed()
        }
    }

    fn heartbeat() -> Draft {
        Draft {
            name: Some("Daily".into()),
            prompt: "Look around".into(),
            cadence: Cadence::Every(60_000),
            target: Target::Agent(AGENT.into()),
            max_runs: None,
            expires_at: None,
            // Otherwise, the first run is at once.
            run_on_create: Some(false),
        }
    }

    fn new_agent(cwd: &str, provider: &str) -> Draft {
        let target = Target::NewAgent(Box::new(NewAgent {
            provider: provider.into(),
            cwd: cwd.into(),
            ..NewAgent::default()
        }));
        Draft {
            target,
            ..heartbeat()
        }
    }

    async fn open(folder: &TestFolder, stage: &Arc<Stage>) -> Arc<Schedules> {
        let audience = Arc::<Stage>::clone(stage);
        Schedules::load(&folder.0, audience).await.unwrap()
    }

    async fn started(folder: &TestFolder, stage: &Arc<Stage>) -> Arc<Schedules> {
        let schedules = open(folder, stage).await;
        schedules.start(Arc::<Stage>::clone(stage)).await;
        schedules
    }

    fn shown(stage: &Stage) -> Vec<(String, String)> {
        let shown = locked(&stage.shown);
        let all = shown.get(AGENT).cloned().unwrap_or_default();
        let one = |one: Going| (one.work.id, one.stop.unwrap_or_default());
        all.into_iter().map(one).collect()
    }

    #[tokio::test]
    async fn a_heartbeat_reaches_its_agent_and_notes_the_answer() {
        let (folder, stage) = (TestFolder::new(), Arc::default());
        let schedules = started(&folder, &stage).await;
        let made = schedules.create(heartbeat()).await.unwrap();
        let ran = schedules.run_once(made.id.as_str()).await.unwrap();
        let [run] = &ran.runs[..] else { panic!() };
        assert_eq!(
            (run.status, run.output.as_deref()),
            (RunStatus::Succeeded, Some("done"))
        );
        let id = made.id.as_str();
        let heard = format!(
            "Schedule \"Daily\" fired (id={id}, run={}).\nLook around",
            run.id
        );
        assert_eq!(*locked(&stage.heard), [heard]);
        // Everything is on the disk.
        let again = open(&folder, &stage).await;
        assert_eq!(again.inspect(id).await.unwrap(), ran);
    }

    #[tokio::test]
    async fn no_second_run_begins_before_the_first_one_ends() {
        let (folder, stage) = (TestFolder::new(), Arc::<Stage>::default());
        let wait = Arc::new(Notify::new());
        *locked(&stage.wait) = Some(Arc::clone(&wait));
        let schedules = started(&folder, &stage).await;
        let id = schedules.create(heartbeat()).await.unwrap().id;
        let first = tokio::spawn({
            let (schedules, id) = (Arc::clone(&schedules), id.clone());
            async move { schedules.run_once(id.as_str()).await }
        });
        while locked(&stage.heard).is_empty() {
            tokio::task::yield_now().await;
        }
        let refused = schedules.run_once(id.as_str()).await.unwrap_err();
        let expected = format!("Schedule {} is already running", id.as_str());
        assert_eq!(refused.to_string(), expected);
        // It can go during its run.
        schedules.delete(id.as_str()).await.unwrap();
        wait.notify_one();
        let gone = first.await.unwrap().unwrap_err();
        assert_eq!(
            gone.to_string(),
            format!("Schedule not found: {}", id.as_str())
        );
        assert!(locked(&schedules.busy).is_empty());
    }

    #[tokio::test]
    async fn due_schedules_run_at_their_time() {
        let (folder, stage) = (TestFolder::new(), Arc::<Stage>::default());
        let schedules = open(&folder, &stage).await;
        let runner: Arc<dyn Runner> = Arc::<Stage>::clone(&stage);
        let made = schedules.create(Draft {
            max_runs: Some(1),
            ..heartbeat()
        });
        let made = made.await.unwrap();
        schedules.look(&runner, made.created_at).await;
        assert!(locked(&stage.heard).is_empty());
        schedules.look(&runner, made.next_run_at.unwrap()).await;
        let ran = schedules.inspect(made.id.as_str()).await.unwrap();
        assert_eq!((ran.status, ran.runs.len()), (Status::Completed, 1));
        assert!(shown(&stage).is_empty());
    }

    #[tokio::test]
    async fn the_workspace_of_a_new_agent_goes_after_the_run() {
        let (folder, stage) = (TestFolder::new(), Arc::<Stage>::default());
        let schedules = started(&folder, &stage).await;
        let cwd = folder.0.to_str().unwrap();
        let id = schedules.create(new_agent(cwd, "mock")).await.unwrap().id;
        let ran = schedules.run_once(id.as_str()).await.unwrap();
        let run = &ran.runs[0];
        assert_eq!(run.status, RunStatus::Succeeded);
        let found = (run.workspace.as_deref(), run.agent.as_deref());
        assert_eq!(found, (Some("w"), Some(AGENT)));
        assert_eq!(*locked(&stage.away), ["w"]);

        // Without an agent, nobody wants the workspace.
        let id = schedules
            .create(new_agent(cwd, "missing"))
            .await
            .unwrap()
            .id;
        let ran = schedules.run_once(id.as_str()).await.unwrap();
        assert_eq!(ran.runs[0].error.as_deref(), Some("no such provider"));
        assert_eq!(locked(&stage.away).len(), 2);
    }

    #[tokio::test]
    async fn a_schedule_ends_with_its_folder() {
        let (folder, stage) = (TestFolder::new(), Arc::default());
        let schedules = started(&folder, &stage).await;
        let cwd = folder.0.join("gone");
        let cwd = cwd.to_str().unwrap();
        let id = schedules.create(new_agent(cwd, "mock")).await.unwrap().id;
        let ran = schedules.run_once(id.as_str()).await.unwrap();
        assert_eq!(ran.status, Status::Completed);
        let error = format!("Working directory {cwd} no longer exists");
        assert_eq!(ran.runs[0].error.as_deref(), Some(&*error));
    }

    #[tokio::test]
    async fn an_agent_shows_its_active_heartbeats() {
        let (folder, stage) = (TestFolder::new(), Arc::<Stage>::default());
        let schedules = started(&folder, &stage).await;
        let id = schedules.create(heartbeat()).await.unwrap().id;
        let id = id.as_str();
        let first = shown(&stage);
        assert_eq!(first[0].0, format!("heartbeat:{id}"));
        schedules.run_once(id).await.unwrap();
        assert_eq!(shown(&stage), first);

        schedules.pause(id).await.unwrap();
        assert!(shown(&stage).is_empty());
        schedules.resume(id).await.unwrap();
        let second = shown(&stage);
        let old = schedules.stop_heartbeat(AGENT, id, &first[0].1).await;
        assert!(matches!(old, Err(Failure::Over)));
        let stopped = schedules.stop_heartbeat(AGENT, id, &second[0].1).await;
        stopped.unwrap();
        assert!(shown(&stage).is_empty() && schedules.list().await.is_empty());
        assert!(!folder.0.join(format!("schedules/{id}.json")).exists());
    }

    #[tokio::test]
    async fn heartbeats_end_with_their_agent() {
        let (folder, stage) = (TestFolder::new(), Arc::<Stage>::default());
        let schedules = open(&folder, &stage).await;
        let id = schedules.create(heartbeat()).await.unwrap().id;
        schedules.end_for("another").await;
        let status =
            async |schedules: &Schedules| schedules.inspect(id.as_str()).await.unwrap().status;
        assert_eq!(status(&schedules).await, Status::Active);
        schedules.end_for(AGENT).await;
        assert_eq!(status(&schedules).await, Status::Completed);

        let id = schedules.create(heartbeat()).await.unwrap().id;
        locked(&stage.gone).insert(AGENT.into());
        // Nobody told the daemon, because it was off.
        let again = open(&folder, &stage).await;
        let found = again.inspect(id.as_str()).await.unwrap();
        assert_eq!(found.status, Status::Completed);
        assert!(shown(&stage).is_empty());
    }

    #[tokio::test]
    async fn an_interrupted_run_fails_and_its_workspace_goes() {
        let (folder, stage) = (TestFolder::new(), Arc::<Stage>::default());
        let schedules = open(&folder, &stage).await;
        let cwd = folder.0.to_str().unwrap();
        let id = schedules.create(new_agent(cwd, "mock")).await.unwrap().id;
        let interrupt = |schedule: &mut Schedule| {
            schedule.begin_by_hand("r", now());
            schedule.place("r", "w", Some(AGENT), now());
            Ok(true)
        };
        schedules.change(&id, interrupt).await.unwrap();
        let again = open(&folder, &stage).await;
        let found = again.inspect(id.as_str()).await.unwrap();
        assert_eq!(found.runs[0].status, RunStatus::Failed);
        assert!(locked(&stage.away).is_empty());
        again.start(Arc::<Stage>::clone(&stage)).await;
        assert_eq!(*locked(&stage.away), ["w"]);
    }

    #[tokio::test]
    async fn a_run_waits_until_the_daemon_is_ready() {
        let (folder, stage) = (TestFolder::new(), Arc::<Stage>::default());
        let schedules = open(&folder, &stage).await;
        let id = schedules.create(heartbeat()).await.unwrap().id;
        let run = schedules.run_once(id.as_str());
        let start = async {
            tokio::task::yield_now().await;
            assert!(locked(&stage.heard).is_empty());
            schedules.stop();
        };
        let (ran, ()) = tokio::join!(run, start);
        assert!(matches!(ran, Err(Failure::Stopped)));
    }

    #[tokio::test]
    async fn leaves_files_alone_that_are_no_schedules() {
        let (folder, stage) = (TestFolder::new(), Arc::<Stage>::default());
        let schedules = open(&folder, &stage).await;
        let id = schedules.create(heartbeat()).await.unwrap().id;
        let own = folder.0.join(format!("schedules/{}.json", id.as_str()));
        let other = folder.0.join("schedules/other.json");
        std::fs::copy(own, &other).unwrap();
        let broken = folder.0.join("schedules/broken.json");
        std::fs::write(&broken, "{").unwrap();
        assert_eq!(open(&folder, &stage).await.list().await.len(), 1);
        assert!(other.exists() && broken.exists());
    }
}
