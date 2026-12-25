//! Looks at the pull requests of the folders that clients show, again and again, and does what is left to do after an
//! answer from a code host.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use paseo_core::pull_requests::{Looks, Outcome};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until};

use super::Daemon;
use crate::code_hosts::{Chore, Question, Server};
use crate::updates::Update;

struct Target {
    question: Question,
    /// `None` until it is known who has the repository.
    host: Option<Server>,
    looks: Looks,
}

/// What came out of looking at the pull requests on one host.
struct Wave {
    host: Server,
    began: Duration,
    outcomes: Vec<(String, Question, Outcome)>,
    pause: Option<Timestamp>,
}

/// Runs until the daemon ends.
pub async fn keep(daemon: Arc<Daemon>) {
    listen(&daemon);
    let start = Instant::now();
    let mut targets: HashMap<String, Target> = HashMap::new();
    let mut waves: JoinSet<Wave> = JoinSet::new();
    let mut busy: HashSet<Server> = HashSet::new();
    let mut paused: HashMap<Server, Duration> = HashMap::new();
    loop {
        for chore in daemon.code_hosts.chores() {
            tokio::spawn(run(Arc::clone(&daemon), chore));
        }
        let now = start.elapsed();
        update(&daemon, &mut targets, now);
        paused.retain(|_, until| *until > now);
        let mut due: HashMap<Server, Vec<(String, Question)>> = HashMap::new();
        for (folder, target) in &mut targets {
            let Some(host) = &target.host else {
                continue;
            };
            let is_due = target.looks.due().is_some_and(|due| due <= now);
            // The others wait, so that one question can be about all of them.
            if is_due && !busy.contains(host) && !paused.contains_key(host) {
                target.looks.begin();
                let same = due.entry(host.clone()).or_default();
                same.push((folder.clone(), target.question.clone()));
            }
        }
        for (host, folders) in due {
            busy.insert(host.clone());
            waves.spawn(look(Arc::clone(&daemon), host, folders, now));
        }
        let next = targets.values().filter_map(|target| {
            let host = target.host.as_ref().filter(|host| !busy.contains(*host))?;
            let due = target.looks.due()?;
            Some(paused.get(host).map_or(due, |until| due.max(*until)))
        });
        // Far away, but not so far that it does not fit into a time.
        let next = next
            .min()
            .unwrap_or(now + Duration::from_secs(24 * 60 * 60));
        tokio::select! {
            () = daemon.code_hosts.wake.notified() => {}
            () = sleep_until(start + next) => {}
            Some(done) = waves.join_next() => {
                let Ok(wave) = done else {
                    // It panicked, and does not say which host it was about.
                    busy.clear();
                    targets.clear();
                    continue;
                };
                let now = start.elapsed();
                busy.remove(&wave.host);
                if let Some(until) = wave.pause {
                    let left = until.duration_since(Timestamp::now());
                    let left = Duration::try_from(left).unwrap_or_default();
                    paused.insert(wave.host, now + left);
                }
                for (folder, question, outcome) in wave.outcomes {
                    if let Some(target) = targets.get_mut(&folder)
                        && target.question == question
                    {
                        target.looks.end(wave.began, now, outcome);
                    }
                }
            }
        }
    }
}

/// Wakes the looks when another branch or commit is checked out somewhere.
fn listen(daemon: &Arc<Daemon>) {
    let followed = Arc::downgrade(daemon);
    daemon.updates.listen(move |update| {
        let Some(daemon) = followed.upgrade() else {
            return false;
        };
        if matches!(&**update, Update::Checkout(_)) {
            daemon.code_hosts.wake.notify_one();
        }
        true
    });
}

/// Brings the targets in line with the folders that somebody follows, and with what is checked out there.
fn update(daemon: &Arc<Daemon>, targets: &mut HashMap<String, Target>, now: Duration) {
    let followed = daemon.code_hosts.followed();
    targets.retain(|folder, _| followed.contains(folder));
    for folder in followed {
        let report = daemon.workspaces.state_of(&folder);
        let question = report.as_ref().and_then(Question::about);
        let Some(question) = question.filter(Question::is_about_a_branch) else {
            targets.remove(&folder);
            continue;
        };
        let known = targets.get(&folder);
        if known.is_none_or(|known| known.question != question) {
            if daemon.code_hosts.settled_host(&question).is_none() {
                let daemon = Arc::clone(daemon);
                let (folder, question) = (folder.clone(), question.clone());
                tokio::spawn(async move {
                    daemon.code_hosts.settle_host(&folder, question).await;
                    daemon.code_hosts.wake.notify_one();
                });
            }
            let target = Target {
                question,
                host: None,
                looks: Looks::new(now),
            };
            targets.insert(folder.clone(), target);
        }
        if let Some(target) = targets.get_mut(&folder)
            && target.host.is_none()
        {
            target.host = daemon.code_hosts.settled_host(&target.question).flatten();
        }
    }
}

async fn look(
    daemon: Arc<Daemon>,
    host: Server,
    folders: Vec<(String, Question)>,
    began: Duration,
) -> Wave {
    let (outcomes, pause) = daemon.code_hosts.look(&host, folders.clone()).await;
    let outcomes = folders.into_iter().zip(outcomes);
    Wave {
        outcomes: outcomes
            .map(|((folder, question), outcome)| (folder, question, outcome))
            .collect(),
        host,
        began,
        pause,
    }
}

async fn run(daemon: Arc<Daemon>, chore: Chore) {
    match chore {
        Chore::Tell(folder) => {
            let places = daemon.workspaces.places().await;
            for workspace in places.in_folder(&folder) {
                let update = Update::Workspace(workspace.to_owned());
                daemon.updates.publish(update);
            }
            daemon.updates.publish(Update::Checkout(folder));
        }
        Chore::Renew(folder) => {
            if let Ok(Some(report)) = daemon.workspaces.repository(&folder).await {
                daemon.code_hosts.renew(&folder, &report).await;
            }
        }
        Chore::FindOrigin { folder, remote } => {
            daemon.code_hosts.find_origin(&folder, &remote).await;
        }
    }
}
