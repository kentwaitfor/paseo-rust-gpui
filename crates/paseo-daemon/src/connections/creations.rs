//! Creations on disk, so that a client that asks again after a crash or a lost connection gets
//! the same agent instead of a second one.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use paseo_core::agents::{Agent, Plan};
use paseo_protocol::{
    CreationSnapshot, CreationSnapshotFailedStage, CreationSnapshotKind, CreationSnapshotPhase,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::describe_agent;
use crate::adapters::files;
use crate::adapters::storage::digest;
use crate::agents::{AgentError, Agents, Follow};

pub struct Creations {
    folder: PathBuf,
    /// One lock for each creation that somebody works on.
    running: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

/// An agent that is asked for. `key` stays the same when a client asks again.
pub struct Order {
    pub key: String,
    /// The request as it came, to recognise another request with the same key.
    pub request: Value,
    /// Without an id in the plan, the daemon chooses one.
    pub plan: Plan,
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
    #[error("agent_request_key_conflict")]
    KeyConflict,
    #[error("agent_id_conflict")]
    TakenId,
    #[error("Previously created agent no longer exists")]
    Gone,
    #[error("The creation cannot be saved: {0}")]
    Storage(#[from] io::Error),
}

/// Hears about each step of a creation.
pub type Tell<'a> =
    dyn Fn(CreationSnapshot) -> futures_util::future::BoxFuture<'a, ()> + Send + Sync + 'a;

impl Creations {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            running: Mutex::default(),
        }
    }

    /// Creates an agent, once for each key. The result can be a failure that the client may try
    /// again. An error means that nothing was tried.
    pub async fn create(
        &self,
        agents: &Agents,
        order: Order,
        tell: &Tell<'_>,
    ) -> Result<CreationSnapshot, CreationError> {
        let identity = digest(&json!(["agent", order.key]));
        let lock = {
            let mut running = self.running.lock().await;
            Arc::clone(running.entry(identity.clone()).or_default())
        };
        let done = {
            let _only_one = lock.lock().await;
            self.create_once(agents, &identity, order, tell).await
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
        agents: &Agents,
        identity: &str,
        order: Order,
        tell: &Tell<'_>,
    ) -> Result<CreationSnapshot, CreationError> {
        let fingerprint = digest(&order.request);
        let mut record = match self.read(identity)? {
            Some(record) if record.fingerprint != fingerprint => {
                return Err(CreationError::KeyConflict);
            }
            Some(record) => record,
            None => {
                let record = first(&order, fingerprint);
                self.write(identity, &record)?;
                record
            }
        };
        self.look_after_a_crash(agents, identity, &mut record)
            .await?;
        let agent_id = record.snapshot.agent_id.clone().unwrap_or_default();
        let ended = record.snapshot.phase == CreationSnapshotPhase::Completed;
        if ended && !agents.exists(&agent_id).await {
            return Err(CreationError::Gone);
        }
        if ended || record.snapshot.outcome_unknown == Some(true) {
            tell(record.snapshot.clone()).await;
            return Ok(record.snapshot);
        }
        self.claim(agents, identity, &agent_id).await?;
        if record.snapshot.phase == CreationSnapshotPhase::Failed {
            let at = &mut record.snapshot;
            at.phase = CreationSnapshotPhase::Accepted;
            at.error = None;
            at.error_code = None;
            at.failed_stage = None;
            at.outcome_unknown = None;
            at.revision += 1;
        }
        tell(record.snapshot.clone()).await;
        record.in_flight = Some(Stage::Agent);
        self.write(identity, &record)?;

        let plan = Plan {
            id: agent_id.clone(),
            ..order.plan
        };
        let mut at_ready = record.snapshot.clone();
        at_ready.revision += 1;
        at_ready.phase = CreationSnapshotPhase::AgentReady;
        let ready: Box<Follow<'_>> = Box::new(|agent| {
            let snapshot = with_agent(at_ready.clone(), &agent);
            Box::pin(async move { tell(snapshot).await })
        });
        match agents.create(plan, &*ready).await {
            Ok(agent) => {
                let mut at = with_agent(at_ready.clone(), &agent);
                at.revision += 1;
                at.phase = CreationSnapshotPhase::Completed;
                record.snapshot = at;
                record.in_flight = None;
            }
            Err(error) => {
                let unknown =
                    !matches!(error, AgentError::TakenId) && agents.exists(&agent_id).await;
                fail(&mut record, error.to_string(), unknown);
            }
        }
        self.write(identity, &record)?;
        tell(record.snapshot.clone()).await;
        Ok(record.snapshot)
    }

    /// An agent that was saved just before the daemon stopped is what the creation made.
    async fn look_after_a_crash(
        &self,
        agents: &Agents,
        identity: &str,
        record: &mut Record,
    ) -> Result<(), CreationError> {
        let Some(stage) = record.in_flight else {
            return Ok(());
        };
        let id = record.snapshot.agent_id.clone().unwrap_or_default();
        match agents.get(&id).await {
            Ok(agent) if stage == Stage::Agent => {
                let mut at = with_agent(record.snapshot.clone(), &agent);
                at.revision += 1;
                at.phase = CreationSnapshotPhase::Completed;
                record.snapshot = at;
                record.in_flight = None;
            }
            _ => {
                fail(record, "agent_request_outcome_unknown".into(), true);
            }
        }
        Ok(self.write(identity, record)?)
    }

    /// Makes sure that an agent's id belongs to one creation only.
    async fn claim(&self, agents: &Agents, identity: &str, id: &str) -> Result<(), CreationError> {
        let path = self
            .folder
            .join(format!("{}.claim", digest(&json!(["agent", id]))));
        match files::read_optional(&path)? {
            Some(owner) if owner == identity => Ok(()),
            None if !agents.exists(id).await => Ok(files::write_private(&path, identity)?),
            _ => Err(CreationError::TakenId),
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

    fn path(&self, identity: &str) -> PathBuf {
        self.folder.join(format!("{identity}.json"))
    }
}

fn first(order: &Order, fingerprint: String) -> Record {
    let chosen = Some(order.plan.id.clone()).filter(|id| !id.is_empty());
    Record {
        fingerprint,
        in_flight: None,
        snapshot: CreationSnapshot {
            kind: CreationSnapshotKind::Agent,
            idempotency_key: order.key.clone(),
            revision: 0,
            phase: CreationSnapshotPhase::Accepted,
            workspace_id: order.plan.workspace_id.clone(),
            agent_id: Some(chosen.unwrap_or_else(|| Uuid::new_v4().to_string())),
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

fn with_agent(mut at: CreationSnapshot, agent: &Agent) -> CreationSnapshot {
    at.agent = Some(describe_agent::agent(agent));
    at.error = None;
    at
}

fn fail(record: &mut Record, error: String, unknown: bool) {
    let at = &mut record.snapshot;
    at.revision += 1;
    at.phase = CreationSnapshotPhase::Failed;
    at.error = Some(error);
    at.failed_stage = Some(CreationSnapshotFailedStage::Agent);
    at.outcome_unknown = Some(unknown);
    if !unknown {
        record.in_flight = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::mock::Mock;
    use crate::adapters::storage::Storage;
    use crate::providers::Provider;

    struct Test {
        agents: Agents,
        creations: Creations,
        folder: TestFolder,
    }

    async fn start(folder: TestFolder) -> Test {
        let mock: Arc<dyn Provider> = Arc::new(Mock);
        let storage = Storage::open(&folder.0).unwrap();
        let agents = Agents::load([("mock", mock)], storage, Arc::default());
        Test {
            agents: agents.await.unwrap(),
            creations: Creations::new(folder.0.join("creations")),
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
            let order = Order {
                key: key.into(),
                request: json!({ "id": id }),
                plan: Plan {
                    id: id.into(),
                    provider: "mock".into(),
                    cwd: cwd.into(),
                    ..Plan::default()
                },
            };
            let tell = |_| -> futures_util::future::BoxFuture<'_, ()> { Box::pin(async {}) };
            self.creations.create(&self.agents, order, &tell).await
        }

        async fn restart(self) -> Self {
            self.agents.close().await;
            drop(self.agents);
            start(self.folder).await
        }
    }

    #[tokio::test]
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
        assert!(matches!(other, Err(CreationError::KeyConflict)));
        let taken = test.create("k2", &id.unwrap(), "/").await;
        assert!(matches!(taken, Err(CreationError::TakenId)));
    }

    #[tokio::test]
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
        let found = test.create("k", "a", &cwd).await.unwrap();
        assert_eq!(found.phase, CreationSnapshotPhase::Completed);
        assert!(found.agent.is_some());
    }
}
