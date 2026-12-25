//! The workers of a data folder. One gets the new terminals. Another one, from the version before,
//! can still have terminals of its own.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::Value;
use tokio::time::{Instant, sleep};

use super::launch::{Launch, LaunchError};
use super::member::{Hear, Leave, Member};
use super::messages::Fit;
use super::owner::{self, Worker};
use super::reaper::{GRACE, ReapError, reap};
use super::record::{self, Record, path_of};
use super::runtime;

/// Every worker counts that may still run, whatever it is good for.
const MOST: usize = 2;
/// How long a worker may take to end after its last terminal.
const LIMIT: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(100);

/// A later Paseo has the terminals, so this one leaves them alone.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "Terminals are held by a newer Paseo (v{version}, worker protocol {protocol}). Update Paseo to v{version} or later to use them, or run `paseo daemon stop` to close them."
)]
pub struct Newer {
    version: String,
    protocol: String,
}

impl Newer {
    pub const CODE: &str = "terminal_worker_incompatible";

    fn of(record: &Record) -> Self {
        Self {
            version: record.paseo_version.clone(),
            protocol: match &record.protocol_version {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            },
        }
    }
}

/// Why nobody can take a new terminal.
#[derive(Debug, thiserror::Error)]
pub enum NoWorker {
    #[error(transparent)]
    Newer(#[from] Newer),
    #[error(
        "{0} terminal workers are already running in {1}; new terminals can open once one of them exits"
    )]
    TooMany(usize, String),
    #[error("No terminal worker can take new terminals")]
    Ending,
    #[error(transparent)]
    Launch(#[from] LaunchError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub struct Workers {
    home: PathBuf,
    launch: Launch,
    hear: Hear,
    newer: Option<Newer>,
    /// Held while one starts, so that there is never more than one new worker.
    starting: tokio::sync::Mutex<()>,
    members: Arc<Mutex<Members>>,
}

#[derive(Default)]
struct Members {
    current: Option<Arc<Member>>,
    /// They get no new terminals.
    others: Vec<Arc<Member>>,
    is_ending: bool,
}

impl Workers {
    /// Takes over the workers that are there, and starts one if none can take new terminals. A
    /// daemon without any is better than no daemon, so nothing here fails.
    pub async fn start(home: PathBuf, launch: Launch, hear: Hear) -> Self {
        let mut workers = Self {
            home,
            launch,
            hear,
            newer: None,
            starting: tokio::sync::Mutex::default(),
            members: Arc::default(),
        };
        let live = workers.sort_out().await;
        workers.newer = live
            .iter()
            .find(|record| Fit::of(&record.protocol_version) == Fit::Newer)
            .map(Newer::of);
        if let Some(newer) = &workers.newer {
            tracing::error!("{newer}");
            prune(&workers.home);
            return workers;
        }
        for fit in [Fit::Current, Fit::Previous] {
            let fitting = |record: &&Record| Fit::of(&record.protocol_version) == fit;
            for record in live.iter().filter(fitting) {
                workers.adopt(record, fit).await;
            }
        }
        prune(&workers.home);
        if let Err(error) = workers.current().await {
            tracing::error!(%error, "there are no terminals until a terminal worker starts");
        }
        workers
    }

    /// Cleans up what nobody can use, and returns the rest.
    async fn sort_out(&self) -> Vec<Record> {
        let records = record::all(&self.home).unwrap_or_else(|error| {
            tracing::error!(%error, "terminal workers cannot be found");
            Default::default()
        });
        for one in &records.unreadable {
            tracing::warn!(path = %one.path.display(), error = one.error, "unreadable terminal worker record");
        }
        let (mut live, mut dead, mut obsolete) = (vec![], vec![], vec![]);
        for one in records.found {
            let record = one.record;
            // Nobody gets terminals back that somebody wanted to end.
            let is_wanted = record.closing.is_none() && record.is_of_this_boot();
            // Without a clear answer from the socket, the secret still proves the worker.
            let is_there = is_wanted
                && matches!(
                    owner::worker(&record).await,
                    Worker::Owned | Worker::Unknown(_)
                );
            if !is_there {
                dead.push(one.path);
            } else if Fit::of(&record.protocol_version) == Fit::Obsolete {
                tracing::warn!(worker = %record.pid, terminals = record.terminals.len(), "ending a terminal worker that is too old");
                obsolete.push(one.path);
            } else {
                live.push(record);
            }
        }
        for (paths, grace) in [(dead, Duration::ZERO), (obsolete, GRACE)] {
            if !paths.is_empty()
                && let Err(error) = reap(&self.home, grace, Some(&paths)).await
            {
                tracing::warn!(%error, "what a terminal worker left may still run");
            }
        }
        live
    }

    async fn adopt(&self, record: &Record, fit: Fit) {
        let member = match self.connect(record.clone()).await {
            Ok(member) => member,
            Err(error) => {
                tracing::warn!(%error, worker = %record.pid, "a terminal worker does not answer, and is left alone");
                return;
            }
        };
        let mut members = self.members();
        if fit == Fit::Current && members.current.is_none() {
            tracing::info!(worker = %record.pid, "took over a terminal worker");
            members.current = Some(member);
        } else {
            tracing::info!(worker = %record.pid, "a terminal worker keeps its terminals, and gets no new ones");
            members.others.push(Arc::clone(&member));
            let (members, home) = (Arc::clone(&self.members), self.home.clone());
            tokio::spawn(async move {
                member.is_empty().await;
                lock(&members)
                    .others
                    .retain(|one| !Arc::ptr_eq(one, &member));
                member.leave(Leave::AfterAnswers).await;
                clean_up_after(&home, &member).await;
            });
        }
    }

    async fn connect(&self, record: Record) -> std::io::Result<Arc<Member>> {
        Member::connect(self.home.clone(), record, Arc::clone(&self.hear)).await
    }

    pub fn newer(&self) -> Option<&Newer> {
        self.newer.as_ref()
    }

    /// The worker for new terminals, which starts if there is none.
    pub async fn current(&self) -> Result<Arc<Member>, NoWorker> {
        if let Some(newer) = &self.newer {
            return Err(newer.clone().into());
        }
        let _only_one = self.starting.lock().await;
        let current = {
            let members = self.members();
            if members.is_ending {
                return Err(NoWorker::Ending);
            }
            members.current.clone()
        };
        if let Some(current) = current
            && current.is_ready().await
        {
            return Ok(current);
        }
        let running = self.running().await?;
        if running >= MOST {
            let home = self.home.display().to_string();
            return Err(NoWorker::TooMany(running, home));
        }
        let record = (self.launch)().await?;
        tracing::info!(worker = %record.pid, runtime = record.runtime, "started a terminal worker");
        let member = self.connect(record).await?;
        let is_ending = {
            let mut members = self.members();
            if !members.is_ending {
                members.current = Some(Arc::clone(&member));
            }
            members.is_ending
        };
        if is_ending {
            member.leave(Leave::Now).await;
            return Err(NoWorker::Ending);
        }
        Ok(member)
    }

    /// How many can still run.
    async fn running(&self) -> std::io::Result<usize> {
        let records = record::all(&self.home)?;
        let mut running = records.unreadable.len();
        for one in records.found {
            if one.record.is_of_this_boot() && owner::worker(&one.record).await.is_open() {
                running += 1;
            }
        }
        Ok(running)
    }

    /// Lets go of all workers. Their terminals go on.
    pub async fn leave(&self) {
        self.members().is_ending = true;
        let _started = self.starting.lock().await;
        let all: Vec<_> = {
            let mut members = self.members();
            let others = std::mem::take(&mut members.others);
            members.current.take().into_iter().chain(others).collect()
        };
        for one in all {
            one.leave(Leave::Now).await;
        }
    }

    /// Ends all terminals in the data folder, also those of a worker that this daemon cannot use.
    pub async fn close(&self) -> Result<(), ReapError> {
        self.leave().await;
        reap(&self.home, GRACE, None).await
    }

    fn members(&self) -> MutexGuard<'_, Members> {
        lock(&self.members)
    }
}

/// A worker takes its record away when it ends. Then nobody needs its copy of the program.
async fn clean_up_after(home: &Path, member: &Member) {
    let path = path_of(home, member.pid());
    let limit = Instant::now() + LIMIT;
    while path.exists() {
        if Instant::now() >= limit {
            tracing::warn!(worker = %member.pid(), "a terminal worker without terminals has not ended yet");
            return;
        }
        sleep(PAUSE).await;
    }
    prune(home);
}

fn prune(home: &Path) {
    if let Err(error) = runtime::prune(home) {
        tracing::warn!(%error, "old copies for terminal workers stay");
    }
}

fn lock(members: &Mutex<Members>) -> MutexGuard<'_, Members> {
    // Every change is a single step.
    members.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;

    use super::super::launch_inside;
    use super::super::link::{Link, PATIENCE};
    use super::super::member::Heard;
    use super::*;
    use crate::adapters::files::TestFolder;

    /// Takes over what is there, and passes on each list of terminals.
    async fn start(home: &Path) -> (Workers, mpsc::UnboundedReceiver<usize>) {
        let (sender, lists) = mpsc::unbounded_channel();
        let hear: Hear = Arc::new(move |_, heard| {
            if let Heard::All(known) = heard {
                let _ = sender.send(known.len());
            }
        });
        let workers = Workers::start(home.into(), launch_inside(home), hear).await;
        (workers, lists)
    }

    fn only_record(home: &Path) -> Record {
        let mut found = record::all(home).unwrap().found;
        assert_eq!(found.len(), 1);
        found.remove(0).record
    }

    #[tokio::test]
    async fn the_connection_to_a_worker_comes_back() {
        let home = TestFolder::new();
        let (workers, mut lists) = start(&home.0).await;
        assert_eq!(lists.recv().await, Some(0));
        let member = workers.current().await.unwrap();

        // A worker has one daemon, so another one that knows the secret takes its place.
        let record = only_record(&home.0);
        let other = Link::open(&record, PATIENCE).await.unwrap();
        assert_eq!(lists.recv().await, Some(0));
        drop(other);
        assert!(Arc::ptr_eq(&workers.current().await.unwrap(), &member));
        assert_eq!(only_record(&home.0).record_id, record.record_id);
        workers.leave().await;
        assert!(matches!(workers.current().await, Err(NoWorker::Ending)));
    }

    #[tokio::test]
    async fn the_worker_of_a_later_paseo_is_left_alone() {
        let home = TestFolder::new();
        let mut later = launch_inside(&home.0)().await.unwrap();
        later.protocol_version = 8.into();
        later.paseo_version = "0.23.0".into();
        record::write(&path_of(&home.0, later.pid), &later).unwrap();

        let (workers, mut lists) = start(&home.0).await;
        let expected = "Terminals are held by a newer Paseo (v0.23.0, worker protocol 8). Update Paseo to v0.23.0 or later to use them, or run `paseo daemon stop` to close them.";
        assert_eq!(workers.newer().unwrap().to_string(), expected);
        let refused = workers.current().await.err().unwrap();
        assert!(matches!(refused, NoWorker::Newer(_)));
        assert!(lists.try_recv().is_err());
        assert_eq!(only_record(&home.0), later);
    }
}
