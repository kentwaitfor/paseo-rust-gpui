//! Keeps what Git says about the workspaces that clients show.
//!
//! Git runs when a workspace is first shown. After that it runs only when something changed in a
//! folder that somebody looks at or where an agent works.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::pin::pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use paseo_core::agents::{Agent, Standing, Status, Visibility};
use paseo_core::git::{Followed, Urgency};
use paseo_core::workspaces::WorkspaceKind;
use paseo_core::workspaces::watching::{Plan, Shown};
use tokio::sync::Semaphore;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{Instant, sleep, sleep_until};

use super::Daemon;
use super::outbox::{Looks, Outbox};
use crate::adapters::git;
use crate::updates::Update;
use crate::workspaces::{Entry, Filter, Kept, Reading};

/// News that comes this close together makes one plan.
const TOGETHER: Duration = Duration::from_millis(150);
/// A folder is still watched for this long after the last look, because users go back and forth.
const PATIENCE: Duration = Duration::from_secs(90);
/// Folders that are read once at the same time.
const FIRST_READS: usize = 2;
/// Folders that are read again at the same time.
const READS: usize = 4;
/// The least time between two readings of a folder.
const GAP: Duration = Duration::from_secs(2);
/// How long to wait after a folder could not be read, longer each time.
const RETRIES: [Duration; 3] = [
    Duration::from_secs(30),
    Duration::from_secs(120),
    Duration::from_secs(300),
];
/// How often a folder is read that cannot be watched. It becomes less often while nothing changes.
const LOOK_AGAIN: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(60));
/// How often to try to watch it, also less often each time.
const WATCH_AGAIN: (Duration, Duration) = (Duration::from_secs(30), Duration::from_secs(300));

struct Watcher {
    task: AbortHandle,
    /// When nobody needs it any more.
    until: Option<Instant>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Runs until the daemon ends.
pub async fn keep(daemon: Arc<Daemon>) {
    let looks = Arc::clone(&daemon.updates.looks);
    listen(&daemon);
    let reads = Arc::new(Semaphore::new(READS));
    let mut watchers: HashMap<String, Watcher> = HashMap::new();
    let mut waiting = VecDeque::new();
    let mut reading: JoinSet<(String, Reading)> = JoinSet::new();
    let mut failed: HashMap<String, (usize, Instant)> = HashMap::new();
    let mut left: HashSet<String> = HashSet::new();
    let mut again = pin!(sleep(Duration::ZERO));
    loop {
        tokio::select! {
            () = looks.notified() => sleep(TOGETHER).await,
            () = &mut again => {}
            Some(done) = reading.join_next() => {
                if let Ok((folder, result)) = done {
                    if result == Reading::Failed {
                        let times = failed.get(&folder).map_or(0, |(times, _)| *times);
                        let wait = RETRIES[times.min(RETRIES.len() - 1)];
                        failed.insert(folder, (times + 1, Instant::now() + wait));
                    } else {
                        left.remove(&folder);
                        failed.remove(&folder);
                    }
                }
                read_next(&daemon, &mut reading, &mut waiting, &left);
                continue;
            }
        }
        let (plan, existing) = plan(&daemon, &left).await;
        let now = Instant::now();
        for folder in &plan.watch {
            let watcher = watchers.entry(folder.clone()).or_insert_with(|| {
                let work = watch(Arc::clone(&daemon), folder.clone(), Arc::clone(&reads));
                let work = git::with_urgency(Urgency::Background, work);
                Watcher {
                    task: tokio::spawn(work).abort_handle(),
                    until: None,
                }
            });
            watcher.until = None;
        }
        left.retain(|folder| plan.read.contains(folder));
        for folder in let_go(&mut watchers, &plan.watch, &existing, now) {
            left.insert(folder);
            looks.notify_one();
        }
        let asked = plan.ask.iter().chain(watchers.keys());
        daemon.code_hosts.follow(asked.cloned().collect());
        failed.retain(|folder, _| plan.read.contains(folder));
        let may = |folder: &String| {
            failed.get(folder).is_none_or(|(_, at)| *at <= now) && !watchers.contains_key(folder)
        };
        waiting = plan.read.into_iter().filter(may).collect();
        read_next(&daemon, &mut reading, &mut waiting, &left);

        let looks = daemon.workspaces.looks().into_values();
        let ends = watchers.values().filter_map(|watcher| watcher.until);
        let retries = failed.values().map(|(_, at)| *at);
        let next = looks.chain(ends).chain(retries.filter(|at| *at > now));
        // Far away, but not so far that it does not fit into a time.
        let never = now + Duration::from_secs(24 * 60 * 60);
        again.as_mut().reset(next.min().unwrap_or(never));
    }
}

/// Ends the watchers that nobody needed for a while, and returns their folders. Those of archived workspaces end at
/// once, because nobody goes back there.
fn let_go(
    watchers: &mut HashMap<String, Watcher>,
    needed: &BTreeSet<String>,
    existing: &HashSet<String>,
    now: Instant,
) -> Vec<String> {
    let mut left = vec![];
    watchers.retain(|folder, watcher| {
        if !existing.contains(folder) {
            return false;
        }
        if !needed.contains(folder) {
            watcher.until.get_or_insert(now + PATIENCE);
        }
        let stays = watcher.until.is_none_or(|until| until > now);
        if !stays {
            left.push(folder.clone());
        }
        stays
    });
    left
}

/// Wakes the plan when an agent does something else, or a workspace is not as before.
fn listen(daemon: &Daemon) {
    let looks = Arc::clone(&daemon.updates.looks);
    let seen: Mutex<HashMap<String, (Option<String>, Standing)>> = Mutex::default();
    daemon.updates.listen(move |update| {
        let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
        let is_news = match &**update {
            Update::Agent(agent) | Update::AsSaved(agent) => {
                let now = (agent.workspace_id.clone(), agent.standing());
                seen.insert(agent.id.clone(), now.clone()) != Some(now)
            }
            Update::Removed { agent, .. } => seen.remove(agent).is_some(),
            Update::Workspace(_) | Update::ProjectRemoved { .. } => true,
            _ => false,
        };
        if is_news {
            looks.notify_one();
        }
        true
    });
}

fn read_next(
    daemon: &Arc<Daemon>,
    reading: &mut JoinSet<(String, Reading)>,
    waiting: &mut VecDeque<String>,
    left: &HashSet<String>,
) {
    while reading.len() < FIRST_READS
        && let Some(folder) = waiting.pop_front()
    {
        let daemon = Arc::clone(daemon);
        let is_left = left.contains(&folder);
        reading.spawn(async move {
            let read = read_once(&daemon, &folder, is_left);
            let result = git::with_urgency(Urgency::Background, read).await;
            (folder, result)
        });
    }
}

/// Also asks the code host, because the regular looks are only for folders where something happens.
async fn read_once(daemon: &Daemon, folder: &str, again: bool) -> Reading {
    let result = daemon.workspaces.read_folder(folder).await;
    if result == Reading::Failed {
        return result;
    }
    let report = daemon.workspaces.state_of(folder);
    if let Some(report) = &report {
        daemon.code_hosts.notice(folder, report);
    }
    if let Some(report) = report
        && (again || !daemon.code_hosts.is_settled(folder, &report))
    {
        let said = match again {
            true => daemon.code_hosts.ask_again(folder, &report).await,
            false => daemon.code_hosts.ask(folder, &report).await,
        };
        if !said.is_answer() {
            return Reading::Failed;
        }
    }
    result
}

/// Whether Git was read there, and the code host asked if there is one.
fn is_settled(daemon: &Daemon, folder: &str) -> bool {
    let report = daemon.workspaces.state_of(folder);
    report.is_some_and(|report| daemon.code_hosts.is_settled(folder, &report))
}

/// Also returns the folders of all workspaces that there are. `left` are the folders that nobody watches any
/// more. Something may have happened there just before.
async fn plan(daemon: &Daemon, left: &HashSet<String>) -> (Plan, HashSet<String>) {
    let looks = daemon.screens.looks();
    let entries = everything(daemon).await;
    let folders = entries.iter().map(|entry| entry.workspace.cwd.as_str());
    daemon.workspaces.forget_others(&folders.clone().collect());
    let existing = folders.map(str::to_owned).collect();
    let recent = daemon.workspaces.looks().into_keys().collect();
    let plan = planned(daemon, &entries, &looks, &recent, left).await;
    (plan, existing)
}

/// How many folders are watched for a client, and at how many the code host is asked only for it.
pub async fn observed(daemon: &Daemon, client: &Outbox) -> (usize, usize) {
    let mut looks = Looks::default();
    client.add_looks(&mut looks);
    let recent = daemon.workspaces.looks_of(client.looker());
    let entries = everything(daemon).await;
    let plan = planned(daemon, &entries, &looks, &recent, &HashSet::new()).await;
    (plan.watch.len(), plan.ask.len())
}

async fn everything(daemon: &Daemon) -> Vec<Entry> {
    let everything = Filter {
        background: true,
        ..Filter::default()
    };
    daemon.workspaces.list(&everything).await
}

/// `recent` are folders where somebody did something a moment ago.
async fn planned(
    daemon: &Daemon,
    entries: &[Entry],
    looks: &Looks,
    recent: &HashSet<String>,
    left: &HashSet<String>,
) -> Plan {
    if looks.is_empty() {
        return Plan::default();
    }
    let agents = daemon.agents.all(false).await;
    let at_agents = agents
        .iter()
        .filter(|agent| looks.agents.contains(&agent.id));
    let (mut workspaces, mut folders) = (HashSet::new(), HashSet::new());
    for agent in at_agents {
        match &agent.workspace_id {
            Some(workspace) => workspaces.insert(workspace.as_str()),
            None => folders.insert(agent.cwd.as_str()),
        };
    }
    let terminals = daemon.terminals.all();
    for terminal in &terminals {
        if looks.terminals.contains(terminal.opened.id.as_str()) {
            workspaces.insert(&terminal.opened.workspace);
        }
    }
    let mut own: HashMap<&str, Vec<&Agent>> = HashMap::new();
    for agent in &agents {
        if let Some(workspace) = &agent.workspace_id {
            own.entry(workspace).or_default().push(agent);
        }
    }
    let shown = entries.iter().filter_map(|entry| {
        let workspace = &entry.workspace;
        let (id, folder) = (workspace.workspace_id.as_str(), workspace.cwd.as_str());
        if workspace.kind == WorkspaceKind::Directory
            || !(looks.all_checkouts || looks.shown.contains(id))
        {
            return None;
        }
        let own = own.get(id).map_or(&[][..], Vec::as_slice);
        let open = own.iter().filter(|one| one.visibility == Visibility::Shown);
        let last = open.clone().map(|agent| agent.updated_at.as_str()).max();
        Some(Shown {
            id,
            folder,
            background: workspace.background,
            looked_at: workspaces.contains(id)
                || folders.contains(folder)
                || recent.contains(folder),
            is_working: own.iter().any(|agent| works(agent)),
            urgency: open.filter_map(|agent| urgency(agent.standing())).min(),
            pinned: workspace.pinned_at.is_some(),
            active_at: last.unwrap_or(&workspace.updated_at),
            // Only a list has room for what Git and the code host say.
            is_read: !looks.shown.contains(id)
                || (is_settled(daemon, folder) && !left.contains(folder)),
            has_pull_request: daemon.code_hosts.has_open_one(folder),
        })
    });
    Plan::new(shown)
}

fn works(agent: &Agent) -> bool {
    let is_shown = agent.visibility == Visibility::Shown;
    (is_shown && agent.status() == Status::Running) || agent.subagents_work_since.is_some()
}

fn urgency(standing: Standing) -> Option<u8> {
    match standing {
        Standing::NeedsInput => Some(0),
        Standing::Failed => Some(1),
        Standing::Waiting => Some(2),
        Standing::Attention => Some(3),
        Standing::Running | Standing::Done => None,
    }
}

/// Reads a folder now and after every change, and fetches what is new at its remote.
async fn watch(daemon: Arc<Daemon>, folder: String, reads: Arc<Semaphore>) {
    let mut watch_again = WATCH_AGAIN.0;
    let mut watch_at = Instant::now();
    let mut pause = LOOK_AGAIN.0;
    let mut kept = None;
    loop {
        if watch_at <= Instant::now() {
            match git::watch(&folder).await {
                Ok(watched) => {
                    let began = Instant::now();
                    let error = follow(&daemon, &folder, &reads, watched, &mut kept).await;
                    tracing::warn!(folder, %error, "a workspace is not watched any more");
                    if began.elapsed() > WATCH_AGAIN.1 {
                        watch_again = WATCH_AGAIN.0;
                    }
                }
                // It can become one again at any time, and asking costs little.
                Err(git::NotWatched::NoRepository) => {
                    watch_again = LOOK_AGAIN.0;
                    kept = None;
                }
                Err(error) => tracing::warn!(folder, %error, "cannot watch a workspace"),
            }
            watch_at = Instant::now() + watch_again;
            watch_again = (watch_again * 2).min(WATCH_AGAIN.1);
        }
        pause = match read(&daemon, &folder, &reads).await {
            Reading::New => LOOK_AGAIN.0,
            _ => (pause * 2).min(LOOK_AGAIN.1),
        };
        keep_fetched(&daemon, &folder, &mut kept).await;
        sleep(pause).await;
    }
}

/// Returns why the folder is not watched any more.
async fn follow(
    daemon: &Daemon,
    folder: &str,
    reads: &Semaphore,
    mut watched: git::Watched,
    kept: &mut Option<Kept>,
) -> impl std::error::Error + use<> {
    loop {
        let began = Instant::now();
        read(daemon, folder, reads).await;
        keep_fetched(daemon, folder, kept).await;
        let followed = match daemon.workspaces.state_of(folder) {
            Some(state) => {
                let base = state
                    .base
                    .as_ref()
                    .and_then(|base| base.reference.as_deref());
                let bases = base.into_iter().chain(state.main.as_deref());
                Followed::new(state.branch.as_deref(), bases, &state.upstream)
            }
            None => Followed::default(),
        };
        if let Err(error) = watched.changed(&followed).await {
            return error;
        }
        sleep_until(began + GAP).await;
    }
}

async fn keep_fetched(daemon: &Daemon, folder: &str, kept: &mut Option<Kept>) {
    let Some(state) = daemon.workspaces.state_of(folder) else {
        return;
    };
    let remote = state.remote.as_deref();
    match kept {
        Some(kept) => kept.has_remote(remote),
        None => {
            if let Some(shared) = git::shared_folder(folder).await {
                *kept = Some(daemon.workspaces.keep_fetched(folder, shared, remote));
            }
        }
    }
}

async fn read(daemon: &Daemon, folder: &str, reads: &Semaphore) -> Reading {
    // It is never closed.
    let _turn = reads.acquire().await;
    daemon.workspaces.read_folder(folder).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::starting::Start;
    use crate::connections::lists::tests::daemon;
    use crate::connections::outbox::Outbox;
    use crate::connections::provider_requests::Form;
    use crate::connections::sessions::Session;
    use crate::workspaces::Looker;

    const LONG: Duration = Duration::from_secs(20);

    async fn branch(daemon: &Daemon, id: &str) -> Option<String> {
        daemon.workspaces.find(id).await?.git?.branch
    }

    async fn becomes(daemon: &Daemon, id: &str, expected: &str) {
        let wait = async {
            while branch(daemon, id).await.as_deref() != Some(expected) {
                sleep(Duration::from_millis(20)).await;
            }
        };
        let done = tokio::time::timeout(LONG, wait).await;
        assert!(done.is_ok(), "it never was {expected}");
    }

    #[tokio::test]
    async fn an_unused_folder_is_watched_for_a_while_but_not_that_of_an_archived_workspace() {
        let now = Instant::now();
        let watcher = || Watcher {
            task: tokio::spawn(std::future::pending::<()>()).abort_handle(),
            until: None,
        };
        let names = ["used", "unused", "archived"].map(str::to_owned);
        let mut watchers = HashMap::from(names.map(|name| (name, watcher())));
        let needed = BTreeSet::from(["used".to_owned()]);
        let existing = HashSet::from(["used", "unused"].map(str::to_owned));

        let left = let_go(&mut watchers, &needed, &existing, now);
        assert!(left.is_empty());
        let watched: BTreeSet<_> = watchers.keys().map(String::as_str).collect();
        assert_eq!(watched, BTreeSet::from(["unused", "used"]));

        let left = let_go(&mut watchers, &needed, &existing, now + PATIENCE);
        assert_eq!(left, ["unused"]);
        assert_eq!(watchers.len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shown_workspaces_are_read_once_and_the_one_in_use_after_each_change() {
        let base = TestFolder::new();
        let git = |folder: &str, command: &str| {
            let folder = base.0.join(folder);
            let person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
            let mut git = std::process::Command::new("git");
            let git = git.args(person).arg("-C").arg(folder);
            assert!(
                git.args(command.split(' '))
                    .start()
                    .unwrap()
                    .wait()
                    .unwrap()
                    .success()
            );
        };
        let mut ids = vec![];
        {
            let before = daemon(&base).await;
            for folder in ["quiet", "used"] {
                let path = base.0.join(folder);
                std::fs::create_dir(&path).unwrap();
                git(folder, "init -q -b main");
                git(folder, "commit -q --allow-empty -m a");
                let opened = before.workspaces.open(path.to_str().unwrap()).await;
                ids.push(opened.unwrap().workspace.workspace_id);
            }
        }
        let daemon = Arc::new(daemon(&base).await);
        let keeping = tokio::spawn(keep(Arc::clone(&daemon)));
        let (client, _inbox) = Outbox::new(&daemon.updates, Session::of("c"), Form::default());
        let screen = daemon.screens.open(&client);
        sleep(TOGETHER * 3).await;
        assert_eq!(branch(&daemon, &ids[0]).await, None, "nobody shows it");

        let agents = daemon.agents.all(true).await;
        let mut told = HashMap::new();
        for id in &ids {
            let entry = daemon.workspaces.find(id).await.unwrap();
            let row = super::super::describe::listed(
                entry,
                vec![],
                &agents,
                &[],
                &client.session.standings,
                &daemon.code_hosts,
            );
            told.insert(id.clone(), row);
        }
        client.follow_workspaces("w".into(), Filter::default(), None, told);
        for id in &ids {
            becomes(&daemon, id, "main").await;
        }
        daemon
            .workspaces
            .look(base.0.join("used").to_str().unwrap(), Looker::Daemon);
        for folder in ["quiet", "used"] {
            git(folder, "switch -q -c next");
        }
        becomes(&daemon, &ids[1], "next").await;
        assert_eq!(branch(&daemon, &ids[0]).await.as_deref(), Some("main"));
        drop(screen);
        keeping.abort();
    }
}
