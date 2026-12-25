//! Changed lines that somebody follows. They are read once for everybody who wants the same.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::join_all;
use paseo_core::git::{Entry, Followed, Urgency};
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, sleep, sleep_until};

use crate::adapters::git::diffs::{
    Body, Comparison, From, LARGEST_DIFF, LARGEST_FILE, MOST_FILES, Places, Rules, Sides, To,
    Unread, base, rules,
};
use crate::adapters::git::{self, Told, Watched};

/// A change counts once nothing has changed for this long.
const QUIET: Duration = Duration::from_millis(150);
/// How often to look at a folder that cannot be watched.
const LOOK_AGAIN: Duration = Duration::from_secs(10);
/// How many steps a slow client may be behind, before everybody waits for it.
const STEPS: usize = 16;

/// Which changes somebody wants to follow.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Wanted {
    /// Where the repository is checked out.
    pub root: String,
    pub from: Start,
    pub to: To,
    pub are_spaces_ignored: bool,
    pub has_colors: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Start {
    At(From),
    /// Where the branch left the one that is named, or else its base.
    Base {
        named: Option<String>,
        /// The worktrees that Paseo made.
        worktrees: PathBuf,
    },
}

/// The changes come in steps: what changed, the lines of each file that are not as before, and the end.
/// If there is another change in between, it starts again with a [`Step::Begin`].
#[derive(Debug, Clone)]
pub enum Step {
    Begin(Begin),
    Lines(Arc<Lines>),
    End(End),
}

#[derive(Debug, Clone)]
pub struct Begin {
    pub revision: u64,
    /// The revision that still has the lines of the files whose lines do not come again. 0 for none.
    pub since: u64,
    pub places: Places,
    /// The files, and whether their lines come.
    pub files: Arc<[(Entry, bool)]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lines {
    pub path: String,
    pub body: Body,
}

#[derive(Debug, Clone)]
pub struct End {
    pub revision: u64,
    /// The files with too many lines.
    pub too_long: Arc<[String]>,
    pub error: Option<Arc<Unread>>,
}

#[derive(Default)]
pub struct LiveDiffs {
    targets: Mutex<HashMap<Wanted, Target>>,
}

/// What reaches a task that reads the same changes for everybody.
struct Target {
    followers: mpsc::UnboundedSender<mpsc::Sender<Step>>,
    calls: Arc<Calls>,
}

#[derive(Default)]
struct Calls {
    somebody_left: Notify,
    read_again: Notify,
}

/// Ends when it is dropped.
pub struct Following {
    steps: mpsc::Receiver<Step>,
    calls: Arc<Calls>,
}

impl Following {
    pub async fn next(&mut self) -> Option<Step> {
        self.steps.recv().await
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        self.steps.close();
        self.calls.somebody_left.notify_one();
    }
}

impl LiveDiffs {
    pub fn follow(self: &Arc<Self>, wanted: Wanted) -> Following {
        let (sender, steps) = mpsc::channel(STEPS);
        let mut targets = self.targets();
        let target = targets.entry(wanted.clone()).or_insert_with(|| {
            let (followers, joining) = mpsc::unbounded_channel();
            let calls = Arc::<Calls>::default();
            let reader = Reader {
                all: Arc::clone(self),
                calls: Arc::clone(&calls),
                joining,
                shown: Shown {
                    wanted,
                    followers: Vec::new(),
                    revision: 0,
                    state: None,
                    rules: None,
                },
            };
            tokio::spawn(reader.run());
            Target { followers, calls }
        });
        // The task only ends after it is taken out of the list.
        let _ = target.followers.send(sender);
        Following {
            steps,
            calls: Arc::clone(&target.calls),
        }
    }

    /// Reads the changes in this checkout again, for those who follow them.
    pub fn read_again(&self, root: &str) {
        for (wanted, target) in &*self.targets() {
            if wanted.root == root {
                target.calls.read_again.notify_one();
            }
        }
    }

    fn targets(&self) -> MutexGuard<'_, HashMap<Wanted, Target>> {
        // Every change is a single step, so the list is whole after a panic.
        self.targets.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What has to be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Due {
    Nothing,
    /// To look whether Git reads the files in another way than before.
    Check,
    Read,
}

struct Reader {
    all: Arc<LiveDiffs>,
    calls: Arc<Calls>,
    joining: mpsc::UnboundedReceiver<mpsc::Sender<Step>>,
    shown: Shown,
}

impl Reader {
    async fn run(mut self) {
        let mut news = News::of(&self.shown.wanted).await;
        let mut due = Due::Read;
        loop {
            while let Ok(follower) = self.joining.try_recv() {
                self.shown.welcome(follower).await;
            }
            if self.shown.followers.is_empty() && self.is_over() {
                return;
            }
            if due == Due::Check {
                due = git::with_urgency(Urgency::Background, self.shown.check()).await;
            }
            if due == Due::Read {
                due = self.read(&mut news).await;
                continue;
            }
            tokio::select! {
                follower = self.joining.recv() => {
                    if let Some(follower) = follower {
                        self.shown.welcome(follower).await;
                    }
                }
                () = self.calls.somebody_left.notified() => {
                    self.shown.followers.retain(|follower| !follower.is_closed());
                }
                () = self.calls.read_again.notified() => {
                    sleep(QUIET).await;
                    due = Due::Read;
                }
                told = news.next() => due = told,
            }
        }
    }

    /// Nobody can come between the look and the end, because that needs the list, too.
    fn is_over(&mut self) -> bool {
        let mut targets = self.all.targets();
        let is_over = self.joining.is_empty();
        if is_over {
            targets.remove(&self.shown.wanted);
        }
        is_over
    }

    /// Reads the changes, and stops early if there are new ones. Returns what has to be done next.
    async fn read(&mut self, news: &mut News) -> Due {
        let is_old = AtomicBool::new(false);
        let mut due = Due::Nothing;
        let mut work = std::pin::pin!(self.shown.read(&is_old));
        loop {
            tokio::select! {
                biased;
                is_done = &mut work => return if is_done { due } else { Due::Read },
                told = news.next(), if due != Due::Read => {
                    due = due.max(told);
                    is_old.store(due == Due::Read, Ordering::Relaxed);
                }
            }
        }
    }
}

/// Tells when the changes may be others.
struct News {
    root: String,
    /// The least that can change one of the sides. `None` if they are always the same.
    counts: Option<Told>,
    /// `None` if the folder cannot be watched.
    watched: Option<Watched>,
    look_at: Instant,
}

impl News {
    async fn of(wanted: &Wanted) -> Self {
        let from = match &wanted.from {
            Start::At(From::Commit(name) | From::Split(name)) => Some(name),
            _ => None,
        };
        let to = match &wanted.to {
            To::Commit(name) => Some(name),
            _ => None,
        };
        let is_name = |name: &&String| {
            let is_hash = name.bytes().all(|byte| byte.is_ascii_hexdigit());
            !(is_hash && matches!(name.len(), 40 | 64))
        };
        let has_names = matches!(wanted.from, Start::Base { .. })
            || from.into_iter().chain(to).any(|name| is_name(&name));
        let mut news = Self {
            root: wanted.root.clone(),
            counts: match wanted.to {
                To::Folder => Some(Told::Files),
                To::Index => Some(Told::Index),
                To::Commit(_) => has_names.then_some(Told::Notes),
            },
            watched: None,
            look_at: Instant::now(),
        };
        news.watch().await;
        news
    }

    async fn watch(&mut self) {
        match git::watch(&self.root).await {
            Ok(watched) => self.watched = Some(watched.after(QUIET)),
            Err(error) => {
                tracing::warn!(folder = self.root, %error, "cannot watch the changes in a checkout");
            }
        }
        self.look_at = Instant::now() + LOOK_AGAIN;
    }

    /// Dropping the future loses nothing.
    async fn next(&mut self) -> Due {
        let told = match &mut self.watched {
            Some(watched) => match watched.changed(&Followed::All).await {
                Ok(told) => told,
                Err(error) => {
                    let folder = &self.root;
                    tracing::warn!(folder, %error, "the changes in a checkout are not watched any more");
                    self.watched = None;
                    self.look_at = Instant::now() + LOOK_AGAIN;
                    Told::Notes
                }
            },
            None => {
                sleep_until(self.look_at).await;
                self.watch().await;
                Told::Notes
            }
        };
        match self.counts {
            Some(least) if told >= least => Due::Read,
            _ => Due::Check,
        }
    }
}

/// What the followers have.
struct Shown {
    wanted: Wanted,
    followers: Vec<mpsc::Sender<Step>>,
    /// The last one that was begun.
    revision: u64,
    /// `None` until the first end.
    state: Option<Arc<State>>,
    /// How Git read the files the last time.
    rules: Option<Rules>,
}

struct State {
    begin: Begin,
    end: End,
    lines: HashMap<String, Known>,
}

#[derive(Clone)]
struct Known {
    identity: u64,
    lines: Arc<Lines>,
}

impl Shown {
    /// Tells a new follower what the others have already.
    async fn welcome(&mut self, follower: mpsc::Sender<Step>) {
        if let Some(state) = self.state.clone() {
            let files = state.begin.files.iter();
            let files = files.map(|(entry, _)| (entry.clone(), entry.is_text));
            let begin = Begin {
                since: 0,
                files: files.collect(),
                ..state.begin.clone()
            };
            let known = begin.files.iter();
            let known = known.filter_map(|(entry, _)| state.lines.get(&entry.path));
            let lines = known.map(|known| Step::Lines(Arc::clone(&known.lines)));
            let steps = [Step::Begin(begin.clone())].into_iter().chain(lines);
            for step in steps.chain([Step::End(state.end.clone())]) {
                if follower.send(step).await.is_err() {
                    return;
                }
            }
        }
        self.followers.push(follower);
    }

    async fn tell(&mut self, step: Step) {
        let told = self
            .followers
            .iter()
            .map(|follower| follower.send(step.clone()));
        let mut told = join_all(told).await.into_iter();
        self.followers
            .retain(|_| told.next().is_some_and(|told| told.is_ok()));
    }

    async fn check(&self) -> Due {
        let (Some(before), Some(state)) = (&self.rules, &self.state) else {
            return Due::Read;
        };
        let files = state.begin.files.iter();
        let paths = files.flat_map(|(entry, _)| [entry.path.as_str(), entry.path_before()]);
        match rules(&self.wanted.root, paths).await {
            Ok(now) if now == *before => Due::Nothing,
            _ => Due::Read,
        }
    }

    /// Reads the changes and tells them. `false` if it stopped early, because they are old already or
    /// nobody wants them any more.
    async fn read(&mut self, is_old: &AtomicBool) -> bool {
        self.revision += 1;
        let mut begun = None;
        let error = match self.read_all(is_old, &mut begun).await {
            Ok(Some(state)) => {
                self.state = Some(Arc::new(state));
                return true;
            }
            Ok(None) => return false,
            Err(error) => error,
        };
        let begin = Begin {
            revision: self.revision,
            since: 0,
            places: Places::default(),
            files: Arc::default(),
        };
        if begun.is_none() {
            self.tell(Step::Begin(begin.clone())).await;
        }
        let end = End {
            revision: self.revision,
            too_long: Arc::default(),
            error: Some(Arc::new(error)),
        };
        self.tell(Step::End(end.clone())).await;
        self.state = Some(Arc::new(State {
            // The files are gone, but not what they were compared with.
            begin: Begin {
                places: match &self.state {
                    Some(state) => state.begin.places.clone(),
                    None => Places::default(),
                },
                ..begin
            },
            end,
            lines: HashMap::new(),
        }));
        true
    }

    /// `None` if it stopped early.
    async fn read_all(
        &mut self,
        is_old: &AtomicBool,
        begun: &mut Option<Begin>,
    ) -> Result<Option<State>, Unread> {
        let revision = self.revision;
        let sides = self.wanted.sides().await?;
        let mut comparison = Comparison::new(&self.wanted.root, &sides).await?;
        if !self.wanted.has_colors {
            comparison = comparison.without_colors();
        }
        let (rules, identities) = comparison.identities().await?;
        self.rules = Some(rules);

        let before = self.state.clone();
        let before = before.filter(|state| state.end.error.is_none());
        let known = |path: &str| before.as_ref()?.lines.get(path);
        let has_too_many = identities.len() > MOST_FILES;
        let files = comparison.entries().zip(&identities);
        let files = files.map(|(entry, &identity)| {
            let is_known = || known(&entry.path).is_some_and(|known| known.identity == identity);
            let is_new = entry.is_text && (has_too_many || !is_known());
            (entry.clone(), is_new)
        });
        let files: Arc<[(Entry, bool)]> = files.collect();
        let begin = Begin {
            revision,
            since: before.as_ref().map_or(0, |state| state.end.revision),
            places: comparison.places.clone(),
            files: Arc::clone(&files),
        };
        *begun = Some(begin.clone());
        self.tell(Step::Begin(begin.clone())).await;

        comparison.select(files.iter().map(|(_, is_new)| *is_new).collect());
        let mut lines = HashMap::new();
        let mut too_long = Vec::new();
        let mut left = LARGEST_DIFF;
        for (place, (entry, is_new)) in files.iter().enumerate() {
            if is_old.load(Ordering::Relaxed) || self.followers.is_empty() {
                return Ok(None);
            }
            if !entry.is_text {
                continue;
            }
            let found = if has_too_many {
                None
            } else if let Some(known) = known(&entry.path).filter(|_| !is_new) {
                Some(known.clone()).filter(|known| known.lines.body.size <= left)
            } else {
                let body = comparison.body(place, LARGEST_FILE, left).await?;
                body.map(|body| Known {
                    identity: identities[place],
                    lines: Arc::new(Lines {
                        path: entry.path.clone(),
                        body,
                    }),
                })
            };
            let Some(found) = found else {
                too_long.push(entry.path.clone());
                continue;
            };
            left -= found.lines.body.size;
            if *is_new {
                self.tell(Step::Lines(Arc::clone(&found.lines))).await;
            }
            lines.insert(entry.path.clone(), found);
        }
        let end = End {
            revision,
            too_long: too_long.into(),
            error: None,
        };
        if is_old.load(Ordering::Relaxed) {
            return Ok(None);
        }
        self.tell(Step::End(end.clone())).await;
        Ok(Some(State { begin, end, lines }))
    }
}

impl Wanted {
    async fn sides(&self) -> Result<Sides, Unread> {
        Ok(Sides {
            from: match &self.from {
                Start::At(from) => from.clone(),
                Start::Base { named, worktrees } => {
                    let base = base(&self.root, named.as_deref(), worktrees).await?;
                    From::Split(base.ok_or(Unread::NothingToCompareWith)?)
                }
            },
            to: self.to.clone(),
            are_spaces_ignored: self.are_spaces_ignored,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    const LONG: Duration = Duration::from_secs(20);

    /// The next steps up to the end.
    async fn steps(following: &mut Following) -> (Begin, Vec<String>, End) {
        let (mut begin, mut paths) = (None, Vec::new());
        loop {
            let step = tokio::time::timeout(LONG, following.next()).await;
            match step.expect("nothing was told").unwrap() {
                Step::Begin(new) => {
                    begin = Some(new);
                    paths.clear();
                }
                Step::Lines(lines) => paths.push(lines.path.clone()),
                Step::End(end) => return (begin.unwrap(), paths, end),
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn only_files_with_other_lines_come_again() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.0.join(name), text).unwrap();
        write("a", "a\n");
        commands(path, &["init -q -b main", "add .", "commit -q -m a"]).await;
        write("a", "b\n");
        write("b", "b\n");
        let diffs = Arc::new(LiveDiffs::default());
        let wanted = Wanted {
            root: path.into(),
            from: Start::At(From::Index),
            to: To::Folder,
            are_spaces_ignored: false,
            has_colors: true,
        };
        let mut first = diffs.follow(wanted.clone());
        let (begin, paths, end) = steps(&mut first).await;
        assert_eq!((begin.since, paths), (0, vec!["a".into(), "b".into()]));
        assert!(end.error.is_none());
        let before = end.revision;
        // Reading must not look like a change.
        let more = tokio::time::timeout(Duration::from_secs(2), first.next()).await;
        assert!(more.is_err(), "{more:?}");

        write("b", "c\n");
        let (begin, paths, end) = steps(&mut first).await;
        assert_eq!((begin.since, paths), (before, vec!["b".into()]));
        let mut second = diffs.follow(wanted);
        let (begin, paths, same) = steps(&mut second).await;
        assert_eq!((begin.since, paths), (0, vec!["a".into(), "b".into()]));
        assert_eq!((same.revision, diffs.targets().len()), (end.revision, 1));
        drop((first, second));
        let left = async {
            while !diffs.targets().is_empty() {
                sleep(Duration::from_millis(10)).await;
            }
        };
        assert!(tokio::time::timeout(LONG, left).await.is_ok());
    }
}
