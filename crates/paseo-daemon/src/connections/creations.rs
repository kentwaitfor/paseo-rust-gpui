//! Creations on disk, so that a client that asks again after a crash or a lost connection gets
//! the same workspace or agent instead of a second one.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use paseo_core::agents::creating::Beginner;
use paseo_core::agents::{Agent, Plan, Visibility, title_from};
use paseo_core::workspaces::{Wishes, Workspace};
use paseo_protocol::{
    CreationSnapshot, CreationSnapshotFailedStage, CreationSnapshotKind, CreationSnapshotPhase,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::naming::Namer;
use super::new_worktrees::{self, Wish};
use super::retiring::Retiring;
use super::{describe, describe_agent};
use crate::adapters::files;
use crate::adapters::storage::digest;
use crate::adapters::uploads::{Content, Words};
use crate::agents::{AgentError, Agents, When, modernize};
use crate::code_hosts::CodeHosts;
use crate::scripts::Scripts;
use crate::updates::{Update, Updates};
use crate::workspaces::{Directory, OpenError, resolved};

pub struct Creations {
    folder: PathBuf,
    /// One lock for each creation that somebody works on.
    running: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    updates: Arc<Updates>,
}

/// What is asked for: a workspace, an agent, or both. `key` stays the same when a client asks
/// again.
pub struct Order {
    pub key: String,
    /// The request as it came, to recognise another request with the same key.
    pub request: Value,
    pub workspace: Option<NewWorkspace>,
    pub agent: Option<NewAgent>,
    /// Finds a better title for a workspace that is made for this.
    pub namer: Option<Namer>,
    /// Prepares the new worktree of that workspace.
    pub prepare: Option<Prepare>,
}

pub type Prepare = Box<dyn FnOnce(&Workspace) + Send + Sync>;

pub struct NewWorkspace {
    pub place: Location,
    pub wishes: Wishes,
    /// Why there will be no such workspace.
    pub refused: Option<&'static str>,
    /// The agent that asks for it.
    pub caller: Option<String>,
}

impl NewWorkspace {
    /// The folder and the project that a new worktree is made from.
    fn source(&self) -> Option<(Option<String>, Option<String>)> {
        match &self.place {
            Location::NewWorktree(source) => {
                Some((source.folder.clone(), self.wishes.project.clone()))
            }
            _ => None,
        }
    }
}

/// Where a new workspace is.
pub enum Location {
    There(String),
    /// In a folder that is made for it.
    NewFolder,
    /// In a worktree that is made for it.
    NewWorktree(Box<Wish>),
}

pub struct NewAgent {
    /// Without an id, the daemon chooses one.
    pub plan: Plan,
    /// Why there will be no such agent.
    pub refused: Option<&'static str>,
    /// Without a choice, as the agent that asks for it.
    pub background: Option<bool>,
    /// The agent that asks for it. The new one works for that agent.
    pub caller: Option<String>,
    /// What the agent starts to work on.
    pub message: Option<FirstMessage>,
    /// What the worktree is made from, if the agent gets one of its own.
    pub worktree: Option<Box<Wish>>,
    pub retiring: Option<Retiring>,
}

pub struct FirstMessage {
    pub id: String,
    pub words: Said,
    /// The JSON Schema that the answer must fit. Only some providers can see to that.
    pub form: Option<Value>,
}

impl FirstMessage {
    async fn read(self, agents: &Agents) -> Result<(String, Content), AgentError> {
        let mut content = match self.words {
            Said::Sent(words) => agents.read_words(words).await?,
            Said::Read(content) => content,
        };
        content.prompt.form = self.form.or(content.prompt.form);
        Ok((self.id, content))
    }
}

pub enum Said {
    Sent(Words),
    /// With its pictures read.
    Read(Content),
}

impl Said {
    pub fn text(&self) -> &str {
        match self {
            Self::Sent(words) => &words.text,
            Self::Read(content) => &content.text,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    fingerprint: String,
    /// What was being done when this was saved.
    in_flight: Option<Stage>,
    snapshot: CreationSnapshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    Workspace,
    Agent,
    Prompt,
}

#[derive(Debug, thiserror::Error)]
pub enum CreationError {
    #[error("{0}_request_key_conflict")]
    KeyConflict(&'static str),
    #[error("{0}_id_conflict")]
    TakenId(&'static str),
    #[error("Previously created {0} no longer exists")]
    Gone(&'static str),
    #[error("Directory not found: {0}")]
    NoFolder(String),
    #[error("{0}")]
    Message(AgentError),
    #[error("The creation cannot be saved: {0}")]
    Storage(#[from] io::Error),
}

impl CreationError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoFolder(_) => "directory_not_found",
            _ => "unknown",
        }
    }
}

/// Why a step failed.
#[derive(Debug, thiserror::Error)]
enum StepError {
    #[error("{0}")]
    Workspace(#[from] OpenError),
    #[error("{0}")]
    Agent(#[from] AgentError),
    #[error("{0}")]
    Refused(&'static str),
    #[error("Agent directory must be inside the workspace source")]
    Outside,
    #[error("Workspace {0} not found")]
    NoWorkspace(String),
    #[error("Caller agent {0} not found")]
    NoCaller(String),
    #[error("Caller agent {0} has no workspace")]
    HomelessCaller(String),
    #[error("Working directory does not exist or is not a directory: {0}")]
    NoFolder(String),
    #[error("{0}")]
    Storage(#[from] io::Error),
}

impl StepError {
    fn code(&self) -> &'static str {
        match self {
            Self::Workspace(error) => error.code(),
            Self::Agent(AgentError::BadOptions(_)) => "provider_options_invalid",
            _ => "unknown",
        }
    }

    /// Why an agent did not get a workspace of its own.
    fn of_an_agent(error: OpenError) -> Self {
        match error {
            OpenError::NotFound(path) => Self::NoFolder(path),
            other => Self::Workspace(other),
        }
    }
}

const WORKSPACE: &str = "workspace";
const AGENT: &str = "agent";

/// Hears about each step of a creation.
pub type Tell<'a> =
    dyn Fn(CreationSnapshot) -> futures_util::future::BoxFuture<'a, ()> + Send + Sync + 'a;

impl Creations {
    pub fn new(folder: PathBuf, updates: Arc<Updates>) -> Self {
        Self {
            folder,
            running: Mutex::default(),
            updates,
        }
    }

    /// How far a creation came. `None` if nobody asked for it yet.
    pub async fn find(
        &self,
        makers: Makers<'_>,
        kind: CreationSnapshotKind,
        key: &str,
    ) -> Result<Option<CreationSnapshot>, CreationError> {
        let kind = match kind {
            CreationSnapshotKind::Workspace => WORKSPACE,
            CreationSnapshotKind::Agent => AGENT,
        };
        let identity = digest(&json!([kind, key]));
        // While this is locked, nobody starts to work on it.
        let running = self.running.lock().await;
        let Some(mut record) = self.read(&identity)? else {
            return Ok(None);
        };
        if let Some(stage) = record.in_flight
            && !running.contains_key(&identity)
        {
            // The daemon stopped in the middle.
            let at = &mut record.snapshot;
            mark_failed(at, outcome_unknown(kind), None, stage, true);
            at.phase = CreationSnapshotPhase::Failed;
            at.revision += 1;
            self.publish(&identity, &record)?;
        }
        drop(running);
        if record.snapshot.phase == CreationSnapshotPhase::Completed {
            makers.check(&record.snapshot).await?;
        }
        Ok(Some(record.snapshot))
    }

    /// Does what is asked, once for each key. The result can be a failure that the client may try
    /// again. An error means that nothing was tried.
    pub async fn create(
        &self,
        makers: Makers<'_>,
        mut order: Order,
        tell: &Tell<'_>,
    ) -> Result<CreationSnapshot, CreationError> {
        let identity = digest(&json!([order.kind(), order.key]));
        // A picture that cannot be used is found before there is a workspace.
        if order.workspace.is_some()
            && let Some(new) = &mut order.agent
            && let Some(message) = new.message.take()
        {
            let read = message.read(makers.agents).await;
            let (id, content) = read.map_err(CreationError::Message)?;
            new.message = Some(FirstMessage {
                id,
                words: Said::Read(content),
                form: None,
            });
        }
        let lock = {
            let mut running = self.running.lock().await;
            Arc::clone(running.entry(identity.clone()).or_default())
        };
        let done = {
            let _only_one = lock.lock().await;
            self.create_once(makers, &identity, order, tell).await
        };
        let mut running = self.running.lock().await;
        // Two owners are left when nobody else waits: this function and the list.
        if Arc::strong_count(&lock) <= 2 {
            running.remove(&identity);
        }
        done
    }

    async fn create_once(
        &self,
        makers: Makers<'_>,
        identity: &str,
        order: Order,
        tell: &Tell<'_>,
    ) -> Result<CreationSnapshot, CreationError> {
        let kind = order.kind();
        let fingerprint = digest(&order.request);
        let record = match self.read(identity)? {
            Some(record) if record.fingerprint != fingerprint => {
                return Err(CreationError::KeyConflict(kind));
            }
            Some(record) => record,
            None => {
                let record = first(&order, fingerprint);
                self.write(identity, &record)?;
                record
            }
        };
        let mut run = Run {
            creations: self,
            makers,
            identity,
            record,
            tell,
        };
        run.look_after_a_crash(&order).await?;
        let at = &run.record.snapshot;
        let ended = at.phase == CreationSnapshotPhase::Completed;
        if ended {
            makers.check(at).await?;
        }
        if ended || at.outcome_unknown == Some(true) {
            tell(at.clone()).await;
            return Ok(run.record.snapshot);
        }
        for (kind, id) in wanted(&order, at) {
            self.claim(makers, identity, kind, id).await?;
        }
        if at.phase == CreationSnapshotPhase::Failed {
            let at = &mut run.record.snapshot;
            at.phase = match at.workspace {
                Some(_) => CreationSnapshotPhase::WorkspaceReady,
                None => CreationSnapshotPhase::Accepted,
            };
            at.error = None;
            at.error_code = None;
            at.failed_stage = None;
            at.outcome_unknown = None;
            at.revision += 1;
            self.publish(identity, &run.record)?;
        }
        tell(run.record.snapshot.clone()).await;
        if let Err(error) = run.steps(order).await {
            run.fail(&error).await?;
        }
        Ok(run.record.snapshot)
    }

    /// Makes sure that an id belongs to one creation only.
    async fn claim(
        &self,
        makers: Makers<'_>,
        identity: &str,
        kind: &'static str,
        id: &str,
    ) -> Result<(), CreationError> {
        let path = self
            .folder
            .join(format!("{}.claim", digest(&json!([kind, id]))));
        match files::read_optional(&path)? {
            Some(owner) if owner == identity => Ok(()),
            None if !makers.have(kind, id).await => Ok(files::write_private(&path, identity)?),
            _ => Err(CreationError::TakenId(kind)),
        }
    }

    fn read(&self, identity: &str) -> io::Result<Option<Record>> {
        let text = files::read_optional(&self.path(identity))?;
        Ok(text.map(|text| serde_json::from_str(&text)).transpose()?)
    }

    fn write(&self, identity: &str, record: &Record) -> io::Result<()> {
        files::private_folder(&self.folder)?;
        let text = serde_json::to_string_pretty(record)?;
        files::write_private(&self.path(identity), &text)
    }

    /// Saves how far a creation came, and tells those who follow it.
    fn publish(&self, identity: &str, record: &Record) -> io::Result<()> {
        self.write(identity, record)?;
        let at = Box::new(record.snapshot.clone());
        self.updates.publish(Update::Creation(at));
        Ok(())
    }

    fn path(&self, identity: &str) -> PathBuf {
        self.folder.join(format!("{identity}.json"))
    }
}

/// Those who make what is asked for.
#[derive(Clone, Copy)]
pub struct Makers<'a> {
    pub agents: &'a Agents,
    pub workspaces: &'a Directory,
    pub scripts: &'a Scripts,
    pub hosts: &'a CodeHosts,
}

impl Makers<'_> {
    /// Whether everything that a creation made is still there.
    async fn check(&self, at: &CreationSnapshot) -> Result<(), CreationError> {
        for (kind, id) in made(at) {
            if !self.have(kind, id).await {
                return Err(CreationError::Gone(kind));
            }
        }
        let workspace = at.workspace.as_ref();
        let workspace = workspace.filter(|_| at.kind == CreationSnapshotKind::Workspace);
        let Some(workspace) = workspace else {
            return Ok(());
        };
        let found = self.workspaces.find(&workspace.id).await;
        let cwd = found.map(|entry| entry.workspace.cwd).unwrap_or_default();
        match tokio::fs::metadata(&cwd).await {
            Ok(found) if found.is_dir() => Ok(()),
            _ => Err(CreationError::NoFolder(cwd)),
        }
    }

    async fn have(&self, kind: &str, id: &str) -> bool {
        if kind == WORKSPACE {
            self.workspaces.find(id).await.is_some()
        } else {
            self.agents.exists(id).await
        }
    }
}

/// One try of a creation.
struct Run<'a, 't> {
    creations: &'a Creations,
    makers: Makers<'a>,
    identity: &'a str,
    record: Record,
    tell: &'a Tell<'t>,
}

impl Run<'_, '_> {
    async fn steps(&mut self, mut order: Order) -> Result<(), StepError> {
        let source = order.workspace.as_ref().and_then(NewWorkspace::source);
        if let Some(new) = order.workspace
            && self.record.snapshot.workspace.is_none()
        {
            self.begin(Stage::Workspace)?;
            if let Some(why) = new.refused {
                return Err(StepError::Refused(why));
            }
            let NewWorkspace {
                place, mut wishes, ..
            } = new;
            let has_new_worktree = matches!(place, Location::NewWorktree(_));
            wishes.id = self.record.snapshot.workspace_id.clone();
            if let Some(caller) = self.caller(new.caller).await? {
                let hidden = caller.visibility == Visibility::Background;
                wishes.background = wishes.background.or(hidden.then_some(true));
                wishes.parent = caller.workspace_id;
            }
            let workspaces = self.makers.workspaces;
            let (entry, describe): (_, fn(_, _, _) -> _) = match place {
                Location::There(path) => {
                    (workspaces.create(&path, wishes).await?, describe::workspace)
                }
                Location::NewFolder => (
                    workspaces.create_managed(wishes).await?,
                    describe::workspace,
                ),
                Location::NewWorktree(wish) => {
                    let made = new_worktrees::make(workspaces, self.makers.hosts, *wish, wishes);
                    let made = Box::pin(made);
                    (made.await?, |entry, _, _| describe::new_worktree(entry))
                }
            };
            if let Some(namer) = order.namer.take() {
                match has_new_worktree {
                    true => namer.name_with_branch(&entry.workspace),
                    false => namer.name(&entry.workspace),
                }
            }
            let scripts = self.makers.scripts.of(&entry.workspace).await;
            let workspace = entry.workspace.clone();
            let id = workspace.workspace_id.clone();
            let described = describe(entry, scripts, self.makers.hosts);
            self.record.in_flight = None;
            let source = workspace.untrusted_source();
            self.reach(CreationSnapshotPhase::WorkspaceReady, |at| {
                at.setup_skipped_reason = source.map(|source| source.warning());
                at.workspace_id = Some(id);
                at.workspace = Some(described);
            })
            .await?;
            if let Some(prepare) = order.prepare.take() {
                prepare(&workspace);
            }
        }
        if let Some(new) = order.agent
            && self.record.snapshot.agent.is_none()
        {
            self.begin(Stage::Agent)?;
            // On the heap, because all that this waits for is too large for a stack in debug builds.
            Box::pin(self.agent(new, source, order.namer, order.prepare)).await?;
        }
        self.record.in_flight = None;
        self.reach(CreationSnapshotPhase::Completed, |_| ()).await?;
        Ok(())
    }

    /// The agent that asks for something new, if one does. It does not have to be open.
    async fn caller(&self, id: Option<String>) -> Result<Option<Agent>, StepError> {
        let Some(id) = id else {
            return Ok(None);
        };
        let found = self.makers.agents.get(&id).await.ok();
        let found = found.filter(|agent| agent.archived_at.is_none());
        found.map(Some).ok_or(StepError::NoCaller(id))
    }

    /// `source` is what the worktree of a new workspace is made from.
    async fn agent(
        &mut self,
        new: NewAgent,
        source: Option<(Option<String>, Option<String>)>,
        namer: Option<Namer>,
        prepare: Option<Prepare>,
    ) -> Result<(), StepError> {
        let NewAgent {
            mut plan,
            refused,
            background,
            caller,
            message,
            worktree,
            retiring,
        } = new;
        let has_place = self.record.snapshot.workspace.is_some()
            || plan.workspace_id.is_some()
            || caller.is_some();
        // The folder counts in these cases only, and then it has to be there.
        if worktree.is_some() || !has_place {
            plan.cwd = resolved(Path::new(&plan.cwd));
            if !Path::new(&plan.cwd).is_dir() {
                return Err(StepError::NoFolder(plan.cwd));
            }
        }
        if let Some(why) = refused {
            return Err(StepError::Refused(why));
        }
        let caller = self.caller(caller).await?;
        let hidden = |agent: &Agent| agent.visibility == Visibility::Background;
        if background.unwrap_or_else(|| caller.as_ref().is_some_and(hidden)) {
            plan.visibility = Visibility::Background;
        }
        if let Some(caller) = &caller {
            plan.work_for(&caller.id);
        }
        let agents = self.makers.agents;
        let at = &self.record.snapshot;
        plan.id = at.agent_id.clone().unwrap_or_default();
        if worktree.is_some() {
            // It gets its place below, whatever else was asked for.
        } else if let Some(workspace) = &at.workspace {
            // Paths without `..`, so this compares whole folders.
            let folder = workspace.workspace_directory.as_deref().unwrap_or_default();
            let in_new_folder = workspace.project_id.is_none() && plan.cwd.trim().is_empty();
            plan.cwd = match in_new_folder {
                true => folder.to_owned(),
                false => resolved(Path::new(&plan.cwd)),
            };
            // The user chose a folder before there was a worktree.
            let around = match source {
                Some((folder, project)) => {
                    let workspaces = self.makers.workspaces;
                    let source = workspaces.source_folder(folder, project.as_deref());
                    resolved(Path::new(&source.await?))
                }
                None => folder.to_owned(),
            };
            if !Path::new(&plan.cwd).starts_with(around) {
                return Err(StepError::Outside);
            }
            // Paseo checks the folder that was asked for, and then uses the workspace's.
            plan.cwd = folder.to_owned();
            plan.workspace_id = Some(workspace.id.clone());
        } else if let Some(id) = &plan.workspace_id {
            // The agent works in the folder of its workspace, whatever else was asked for.
            let entry = self.makers.workspaces.find(id).await;
            let entry = entry.filter(|entry| entry.workspace.archived_at.is_none());
            let Some(entry) = entry else {
                return Err(StepError::NoWorkspace(id.clone()));
            };
            plan.cwd = entry.workspace.cwd;
        } else if let Some(caller) = &caller {
            let Some(workspace) = &caller.workspace_id else {
                return Err(StepError::HomelessCaller(caller.id.clone()));
            };
            plan.workspace_id = Some(workspace.clone());
            plan.cwd.clone_from(&caller.cwd);
        }
        let id = plan.id.clone();
        // A picture that cannot be used is found before there is an agent.
        let message = match message {
            Some(message) => Some(message.read(agents).await?),
            None => None,
        };
        let title = message.as_ref();
        let title = title.and_then(|(_, content)| title_from(&content.text));
        let (mut namer, mut unnamed, mut made) = (namer, None, None);
        if let Some(wish) = worktree {
            let wishes = Wishes {
                title,
                background: background.or(caller.as_ref().is_some_and(hidden).then_some(true)),
                parent: caller.as_ref().and_then(|one| one.workspace_id.clone()),
                expects_agent: true,
                ..Wishes::default()
            };
            let Makers {
                workspaces, hosts, ..
            } = self.makers;
            let made_now = Box::pin(new_worktrees::make(workspaces, hosts, *wish, wishes));
            let workspace = made_now.await?.workspace;
            if let Some(namer) = namer.take() {
                namer.name_with_branch(&workspace);
            }
            if let Some(prepare) = prepare {
                prepare(&workspace);
            }
            plan.cwd.clone_from(&workspace.cwd);
            plan.workspace_id = Some(workspace.workspace_id.clone());
            made = Some(workspace.workspace_id);
        } else if plan.workspace_id.is_none() {
            let wishes = Wishes {
                title,
                background: Some(plan.visibility == Visibility::Background),
                expects_agent: true,
                ..Wishes::default()
            };
            let folder = resolved(Path::new(&plan.cwd));
            let made = self.makers.workspaces.create(&folder, wishes).await;
            let workspace = made.map_err(StepError::of_an_agent)?.workspace;
            plan.cwd.clone_from(&workspace.cwd);
            plan.workspace_id = Some(workspace.workspace_id.clone());
            unnamed = Some(workspace);
        }
        let agent = match open(agents, plan).await {
            Ok(agent) => agent,
            Err(error) => {
                if let (Some(retiring), Some(workspace)) = (&retiring, &made) {
                    retiring.undo(workspace).await;
                }
                return Err(error.into());
            }
        };
        let leaver = retiring.as_ref().and_then(|one| one.leaver(&id));
        self.record.in_flight = message.as_ref().map(|_| Stage::Prompt);
        self.reach(CreationSnapshotPhase::AgentReady, |at| {
            at.workspace_id = agent.workspace_id.clone().or(at.workspace_id.take());
            at.agent = Some(describe_agent::agent(&agent));
        })
        .await?;
        let Some((message, content)) = message else {
            agents.announce(&id).await?;
            if let Some(leaver) = leaver {
                leaver.leave(false, made);
            }
            return Ok(());
        };
        let started = match caller {
            Some(caller) => {
                let sender = agents.sender(&caller.id).await;
                agents.begin(&id, content, sender, &message).await
            }
            None => {
                let sent = agents.give(&id, content, None, Some(&message), When::Instead, None);
                sent.await.map(drop)
            }
        };
        if let Some(leaver) = leaver {
            leaver.leave(started.is_ok(), made);
        }
        let agent = describe_agent::agent(&agents.announce(&id).await?);
        if let (Some(namer), Some(workspace)) = (namer, unnamed) {
            namer.name(&workspace);
        }
        self.record.in_flight = None;
        match started {
            Ok(()) => {
                self.reach(CreationSnapshotPhase::PromptStarted, |at| {
                    at.agent = Some(agent);
                })
                .await?;
            }
            // The agent is there and shows what went wrong, so its creation did not fail.
            Err(error) => {
                tracing::warn!(%error, agent = id, "the first message was not delivered");
                self.record.snapshot.agent = Some(agent);
            }
        }
        Ok(())
    }

    /// Saves what is being done, so that a crash in the middle can be told from one before.
    fn begin(&mut self, stage: Stage) -> io::Result<()> {
        self.record.in_flight = Some(stage);
        self.creations.write(self.identity, &self.record)
    }

    /// Saves and tells how far the creation came.
    async fn reach(
        &mut self,
        phase: CreationSnapshotPhase,
        change: impl FnOnce(&mut CreationSnapshot),
    ) -> io::Result<()> {
        let at = &mut self.record.snapshot;
        change(at);
        at.revision += 1;
        at.phase = phase;
        self.creations.publish(self.identity, &self.record)?;
        (self.tell)(self.record.snapshot.clone()).await;
        Ok(())
    }

    async fn fail(&mut self, error: &StepError) -> io::Result<()> {
        let stage = self.record.in_flight.unwrap_or(Stage::Agent);
        let at = &self.record.snapshot;
        let code = error.code();
        let unknown = match stage {
            Stage::Prompt => true,
            // Paseo is only sure of these reasons.
            Stage::Workspace => !["directory_not_found", "source_required"].contains(&code),
            // It was saved, so it is there after the restart.
            Stage::Agent if matches!(error, StepError::Agent(AgentError::Closing)) => true,
            Stage::Agent => {
                let id = at.agent_id.as_deref().unwrap_or_default();
                !matches!(error, StepError::Agent(AgentError::TakenId))
                    && self.makers.agents.exists(id).await
            }
        };
        if !unknown {
            self.record.in_flight = None;
        }
        self.failed(error.to_string(), Some(code), stage, unknown)
            .await
    }

    async fn failed(
        &mut self,
        error: String,
        code: Option<&str>,
        stage: Stage,
        unknown: bool,
    ) -> io::Result<()> {
        self.reach(CreationSnapshotPhase::Failed, |at| {
            mark_failed(at, error, code, stage, unknown);
        })
        .await
    }

    /// An agent that was saved just before the daemon stopped is what the creation made, if
    /// nothing else was asked for.
    async fn look_after_a_crash(&mut self, order: &Order) -> io::Result<()> {
        let Some(stage) = self.record.in_flight else {
            return Ok(());
        };
        let only_agent = order.workspace.is_none()
            && order
                .agent
                .as_ref()
                .is_some_and(|new| new.message.is_none());
        let id = self.record.snapshot.agent_id.clone().unwrap_or_default();
        if stage == Stage::Agent
            && only_agent
            && let Ok(agent) = self.makers.agents.get(&id).await
        {
            self.record.in_flight = None;
            return self
                .reach(CreationSnapshotPhase::Completed, |at| {
                    at.agent = Some(describe_agent::agent(&agent));
                    at.error = None;
                    at.error_code = None;
                    at.failed_stage = None;
                    at.outcome_unknown = None;
                })
                .await;
        }
        if self.record.snapshot.outcome_unknown == Some(true) {
            return Ok(());
        }
        let error = outcome_unknown(order.kind());
        self.failed(error, None, stage, true).await
    }
}

async fn open(agents: &Agents, mut plan: Plan) -> Result<Agent, AgentError> {
    let offer = agents.offer(&plan.provider, &plan.cwd).await?;
    if let Some(provider) = agents.catalogs().provider(&plan.provider) {
        modernize(&*provider, &mut plan.config);
    }
    let beginner = Beginner {
        provider: &plan.provider,
        mode: plan.config.mode.as_deref(),
        modes: &offer.modes,
        silencer: None,
        caller: None,
        unattended: false,
    };
    plan.config.mode = beginner.begin(&mut Map::new())?;
    agents.create(plan).await
}

fn mark_failed(
    at: &mut CreationSnapshot,
    error: String,
    code: Option<&str>,
    stage: Stage,
    unknown: bool,
) {
    at.error = Some(error);
    at.error_code = code.map(str::to_owned);
    at.failed_stage = Some(match stage {
        Stage::Workspace => CreationSnapshotFailedStage::Workspace,
        Stage::Agent => CreationSnapshotFailedStage::Agent,
        Stage::Prompt => CreationSnapshotFailedStage::Prompt,
    });
    at.outcome_unknown = Some(unknown);
}

/// The daemon stopped in the middle, so nobody knows how far it came.
fn outcome_unknown(kind: &str) -> String {
    format!("{kind}_request_outcome_unknown")
}

impl Order {
    fn kind(&self) -> &'static str {
        match self.workspace {
            Some(_) => WORKSPACE,
            None => AGENT,
        }
    }
}

fn first(order: &Order, fingerprint: String) -> Record {
    let chosen = |new: &NewAgent| {
        let id = Some(new.plan.id.clone()).filter(|id| !id.is_empty());
        id.unwrap_or_else(|| Uuid::new_v4().to_string())
    };
    let agent = order.agent.as_ref();
    let workspace_id = match &order.workspace {
        Some(new) => {
            let id = new.wishes.id.clone();
            Some(id.unwrap_or_else(|| format!("wks_{:016x}", rand::random::<u64>())))
        }
        None => agent.and_then(|new| new.plan.workspace_id.clone()),
    };
    Record {
        fingerprint,
        in_flight: None,
        snapshot: CreationSnapshot {
            kind: match order.workspace {
                Some(_) => CreationSnapshotKind::Workspace,
                None => CreationSnapshotKind::Agent,
            },
            idempotency_key: order.key.clone(),
            revision: 0,
            phase: CreationSnapshotPhase::Accepted,
            workspace_id,
            agent_id: agent.map(chosen),
            workspace: None,
            agent: None,
            error: None,
            setup_skipped_reason: None,
            error_code: None,
            failed_stage: None,
            outcome_unknown: None,
        },
    }
}

/// What a finished creation made.
fn made(at: &CreationSnapshot) -> impl Iterator<Item = (&'static str, &str)> {
    let workspace = at.workspace.as_ref().and(at.workspace_id.as_deref());
    let agent = at.agent_id.as_deref();
    let both = [
        workspace.map(|id| (WORKSPACE, id)),
        agent.map(|id| (AGENT, id)),
    ];
    both.into_iter().flatten()
}

/// The ids that a creation needs for itself.
fn wanted<'a>(
    order: &Order,
    at: &'a CreationSnapshot,
) -> impl Iterator<Item = (&'static str, &'a str)> {
    let workspace = order.workspace.as_ref().and(at.workspace_id.as_deref());
    let agent = at.agent_id.as_deref();
    let both = [
        workspace.map(|id| (WORKSPACE, id)),
        agent.map(|id| (AGENT, id)),
    ];
    both.into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::mock::Mock;
    use crate::adapters::storage::Storage;
    use crate::catalogs::{Catalogs, Known, Providers};
    use crate::providers::Provider;
    use crate::workspaces::Filter;

    fn agent(id: &str, cwd: &str, text: Option<&str>) -> NewAgent {
        NewAgent {
            refused: None,
            background: None,
            caller: None,
            plan: Plan {
                id: id.into(),
                provider: "mock".into(),
                cwd: cwd.into(),
                ..Plan::default()
            },
            message: text.map(|text| FirstMessage {
                id: "m".into(),
                words: Said::Sent(text.into()),
                form: None,
            }),
            worktree: None,
            retiring: None,
        }
    }

    /// Keeps the test provider busy.
    const HOLD: &str = "hold a running shell tool call for 60000ms";

    struct Test {
        agents: Agents,
        workspaces: Directory,
        scripts: Scripts,
        hosts: CodeHosts,
        creations: Creations,
        folder: TestFolder,
    }

    async fn start(folder: TestFolder) -> Test {
        let mock: Arc<dyn Provider> = Arc::new(Mock::default());
        let storage = Storage::open(&folder.0).unwrap();
        let agents = Agents::load(
            Arc::new(Catalogs::new(
                Known::new(Providers::from([("mock".to_owned(), mock)])),
                "/".into(),
                Arc::default(),
            )),
            storage,
            Arc::default(),
        );
        Test {
            agents: agents.await.unwrap(),
            workspaces: Directory::load(&folder.0, "s".into(), folder.0.clone(), Arc::default())
                .unwrap(),
            scripts: Scripts::new(Arc::default()),
            hosts: CodeHosts::default(),
            creations: Creations::new(folder.0.join("creations"), Arc::default()),
            folder,
        }
    }

    impl Test {
        async fn create(
            &self,
            key: &str,
            id: &str,
            cwd: &str,
        ) -> Result<CreationSnapshot, CreationError> {
            self.order(key, json!({ "id": id }), None, Some(agent(id, cwd, None)))
                .await
        }

        async fn order(
            &self,
            key: &str,
            request: Value,
            workspace: Option<NewWorkspace>,
            agent: Option<NewAgent>,
        ) -> Result<CreationSnapshot, CreationError> {
            let order = Order {
                key: key.into(),
                request,
                workspace,
                agent,
                namer: None,
                prepare: None,
            };
            let makers = Makers {
                agents: &self.agents,
                workspaces: &self.workspaces,
                scripts: &self.scripts,
                hosts: &self.hosts,
            };
            let phases = std::sync::Mutex::new(vec![]);
            let tell = |at: CreationSnapshot| -> futures_util::future::BoxFuture<'_, ()> {
                phases.lock().unwrap().push(at.phase);
                Box::pin(async {})
            };
            let made = self.creations.create(makers, order, &tell).await;
            if let Ok(made) = &made {
                assert_eq!(phases.lock().unwrap().last(), Some(&made.phase));
            }
            made
        }

        async fn restart(self) -> Self {
            self.agents.close().await;
            drop(self.agents);
            start(self.folder).await
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn one_key_makes_one_agent_also_after_a_restart() {
        let test = start(TestFolder::new()).await;
        let (first, second) = tokio::join!(test.create("k", "", "/"), test.create("k", "", "/"));
        let id = first.unwrap().agent_id;
        assert_eq!(second.unwrap().agent_id, id);
        let test = test.restart().await;
        let again = test.create("k", "", "/").await.unwrap();
        assert_eq!(again.agent_id, id);
        assert_eq!(test.agents.all(true).await.len(), 1);
        let other = test.create("k", "x", "/").await;
        assert!(matches!(other, Err(CreationError::KeyConflict(AGENT))));
        let taken = test.create("k2", &id.unwrap(), "/").await;
        assert!(matches!(taken, Err(CreationError::TakenId(AGENT))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_failure_can_be_tried_again_and_a_crash_finds_what_was_made() {
        let test = start(TestFolder::new()).await;
        let folder = test.folder.0.join("later");
        let cwd = folder.to_string_lossy().into_owned();
        let failed = test.create("k", "a", &cwd).await.unwrap();
        assert_eq!(failed.outcome_unknown, Some(false));
        std::fs::create_dir(&folder).unwrap();
        let made = test.create("k", "a", &cwd).await.unwrap();
        assert_eq!(made.phase, CreationSnapshotPhase::Completed);

        let identity = digest(&json!(["agent", "k"]));
        let mut record = test.creations.read(&identity).unwrap().unwrap();
        record.in_flight = Some(Stage::Agent);
        record.snapshot.phase = CreationSnapshotPhase::Accepted;
        record.snapshot.agent = None;
        test.creations.write(&identity, &record).unwrap();
        // Whoever only looks is not told what happened, because nobody can know.
        let find = |key: &'static str| {
            let makers = Makers {
                agents: &test.agents,
                workspaces: &test.workspaces,
                scripts: &test.scripts,
                hosts: &test.hosts,
            };
            test.creations
                .find(makers, CreationSnapshotKind::Agent, key)
        };
        let seen = find("k").await.unwrap().unwrap();
        assert_eq!(seen.error.as_deref(), Some("agent_request_outcome_unknown"));
        assert_eq!(seen.outcome_unknown, Some(true));
        assert!(find("other").await.unwrap().is_none());

        let found = test.create("k", "a", &cwd).await.unwrap();
        assert_eq!(found.phase, CreationSnapshotPhase::Completed);
        assert!(found.agent.is_some());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_agent_gets_a_workspace_or_works_in_the_folder_of_its_own() {
        let test = start(TestFolder::new()).await;
        let cwd = test.folder.0.to_string_lossy().into_owned();
        let new = agent("a", &cwd, Some("Do it\nnow"));
        let made = test.order("k", json!(1), None, Some(new)).await.unwrap();
        let id = made.workspace_id.unwrap();
        let entry = test.workspaces.find(&id).await.unwrap();
        assert_eq!(entry.workspace.title.as_deref(), Some("Do it"));

        let mut second = agent("b", "/", None);
        second.plan.workspace_id = Some(id.clone());
        let made = test.order("k2", json!(2), None, Some(second)).await;
        assert_eq!(made.unwrap().workspace_id, Some(id));
        let agent = test.agents.get("b").await.unwrap();
        assert_eq!(agent.cwd, entry.workspace.cwd);
        test.agents.close().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_an_agent_makes_belongs_to_it() {
        let test = start(TestFolder::new()).await;
        let cwd = test.folder.0.to_string_lossy().into_owned();
        let mut parent = agent("p", &cwd, None);
        parent.background = Some(true);
        let made = test.order("k", json!(1), None, Some(parent)).await.unwrap();
        let home = made.workspace_id;

        let mut child = agent("c", "/no/such", Some(HOLD));
        child.caller = Some("p".into());
        let made = test.order("k2", json!(2), None, Some(child)).await.unwrap();
        assert_eq!((made.error, &made.workspace_id), (None, &home));
        let child = test.agents.get("c").await.unwrap();
        assert_eq!((child.parent(), &child.cwd), (Some("p"), &cwd));
        assert_eq!(child.visibility, Visibility::Background);
        assert!(child.turn().is_some());

        let place = |caller: &str| NewWorkspace {
            place: Location::There(cwd.clone()),
            wishes: Wishes::default(),
            refused: None,
            caller: Some(caller.into()),
        };
        let made = test.order("k3", json!(3), Some(place("p")), None).await;
        let workspace = made.unwrap().workspace.unwrap();
        assert_eq!(workspace.parent_workspace_id, home);
        assert_eq!(workspace.background, Some(true));

        test.agents.archive("p").await.unwrap();
        let refused = test.order("k4", json!(4), Some(place("p")), None).await;
        let why = refused.unwrap().error;
        assert_eq!(why.as_deref(), Some("Caller agent p not found"));
        test.agents.close().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_workspace_comes_with_an_agent_that_works() {
        let test = start(TestFolder::new()).await;
        let cwd = test.folder.0.to_string_lossy().into_owned();
        let place = |path: &str| NewWorkspace {
            place: Location::There(path.into()),
            wishes: Wishes::default(),
            refused: None,
            caller: None,
        };
        let both = |key: &'static str, agent| {
            let request = json!({ "key": key });
            test.order(key, request, Some(place(&cwd)), Some(agent))
        };
        let made = both("k", agent("a", &cwd, Some(HOLD))).await.unwrap();
        assert_eq!(made.phase, CreationSnapshotPhase::Completed);
        let workspace = made.workspace.unwrap().id;
        let agent_now = test.agents.get("a").await.unwrap();
        assert_eq!(agent_now.workspace_id, Some(workspace));
        assert!(agent_now.turn().is_some());

        let outside = both("k2", agent("b", "/", None)).await.unwrap();
        assert_eq!(
            outside.failed_stage,
            Some(CreationSnapshotFailedStage::Agent)
        );
        assert_eq!(outside.outcome_unknown, Some(false));
        let nowhere = test.order("k3", json!({}), Some(place("/no/such")), None);
        let nowhere = nowhere.await.unwrap();
        assert_eq!(nowhere.error_code.as_deref(), Some("directory_not_found"));
        assert_eq!(nowhere.outcome_unknown, Some(false));

        // The answer of a repeated request has to be true still.
        let folder = test.folder.0.join("later");
        std::fs::create_dir(&folder).unwrap();
        let path = folder.to_string_lossy().into_owned();
        let ask = || test.order("k4", json!({}), Some(place(&path)), None);
        assert!(ask().await.unwrap().workspace.is_some());
        assert!(ask().await.unwrap().workspace.is_some());
        std::fs::remove_dir(&folder).unwrap();
        let gone = ask().await;
        assert!(matches!(gone, Err(CreationError::NoFolder(there)) if there == path));

        let mut unreadable = agent("c", &cwd, None);
        let words = Words {
            pictures: vec![("image/png".into(), "?".into())],
            ..Words::default()
        };
        unreadable.message = Some(FirstMessage {
            id: "m".into(),
            words: Said::Sent(words),
            form: None,
        });
        let before = test.workspaces.list(&Filter::default()).await.len();
        let refused = both("k4", unreadable).await;
        assert!(matches!(refused, Err(CreationError::Message(_))));
        assert_eq!(test.workspaces.list(&Filter::default()).await.len(), before);
        test.agents.close().await;
    }
}
