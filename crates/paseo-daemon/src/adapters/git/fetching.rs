//! Fetches from `origin` without anybody asking.
//!
//! Git downloads into a folder of its own first. A download that breaks off leaves nothing in the
//! repository, where Git would keep the parts for weeks.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::Arc;
use std::time::Duration;

use paseo_core::git::{BadNews, Moved, News};
use tokio::sync::OnceCell;

use super::command::{Call, Failure, run};
use stage::Stage;

mod stage;

/// How long a fetch may take.
const LIMIT: Duration = Duration::from_secs(120);
/// How long it may take to move branches.
const SHORT_LIMIT: Duration = Duration::from_secs(30);
/// How much Git may say about what is new, in bytes.
const LONGEST: usize = 64 * 1024 * 1024;
/// What is written down about a branch that moved.
const REASON: &str = "fetch origin --prune (paseo background fetch)";
/// Git must not tidy up the repository, which can take minutes.
const QUIET: [&str; 6] = [
    "-c",
    "maintenance.auto=false",
    "-c",
    "gc.auto=0",
    "-c",
    "fetch.writeCommitGraph=false",
];

#[derive(Debug, thiserror::Error)]
pub enum NotFetched {
    #[error(transparent)]
    Git(#[from] Failure),
    #[error(transparent)]
    News(#[from] BadNews),
    #[error(transparent)]
    System(#[from] std::io::Error),
    #[error("Git fetch failed (exit code: 1)\n{0}")]
    Incomplete(String),
    /// Everything else was fetched.
    #[error("Git fetch rejected ref updates: {names}\n{said}")]
    Rejected { names: String, said: String },
}

/// Gets what is new at the `origin` of a repository, and forgets the branches that are gone there.
/// Nobody is asked for a password.
pub async fn fetch(folder: &str) -> Result<(), NotFetched> {
    let objects = run(folder, &["rev-parse", "--git-path", "objects"]).await?;
    let objects = Path::new(folder).join(objects.text().trim());
    let stage = Arc::new(blocking(move || Stage::new(objects)).await?);
    let repository = Repository {
        folder,
        bus: bus().await,
    };
    let fetched = match can_plan().await {
        true => repository.fetch_as_planned(&stage).await,
        false => repository.fetch_twice(&stage).await,
    };
    // Deleting the folder can take a while.
    let _ = tokio::task::spawn_blocking(move || drop(stage)).await;
    fetched
}

struct Repository<'a> {
    folder: &'a str,
    bus: Option<OsString>,
}

impl Repository<'_> {
    fn call(&self, args: &[&str], limit: Duration) -> Call<'_> {
        let bus = self
            .bus
            .clone()
            .map(|bus| ("DBUS_SESSION_BUS_ADDRESS", bus));
        let call = Call::new(self.folder, args).alone(limit);
        call.in_english().variables(bus)
    }

    fn fetch(&self, how: &[&str]) -> Call<'_> {
        let what = ["--prune", "--no-recurse-submodules", "origin"];
        let call = self.call(&QUIET, LIMIT).and(&["fetch"]);
        call.and(how).and(&what)
    }

    /// Git downloads everything and says what it would change.
    async fn fetch_as_planned(&self, stage: &Arc<Stage>) -> Result<(), NotFetched> {
        let call = self.fetch(&["--dry-run", "--porcelain"]);
        let call = call.variables(stage.variables()).at_most(LONGEST);
        let (printed, failure) = match call.run().await {
            Ok(printed) => (printed.whole("git fetch")?, None),
            Err(Failure::Refused {
                code,
                printed,
                said,
                ..
            }) if code == "1" => (printed, Some(said)),
            Err(error) => return Err(error.into()),
        };
        let news = News::read(&printed)?;
        if let Some(said) = failure.as_ref()
            && news.rejected.is_empty()
        {
            // Then something is missing, and the plan says nothing.
            return Err(NotFetched::Incomplete(said.clone()));
        }
        if !news.updates.is_empty() {
            deliver(stage).await?;
        }
        // Without `a`, there can be an `a/b`. If the first step fails, the second one still counts.
        let gone = self.change(&news.gone, Moved::deletions).await;
        let moved = self.change(&news.updates, Moved::updates).await;
        gone.and(moved)?;
        match failure {
            None => Ok(()),
            Some(said) => Err(NotFetched::Rejected {
                names: news.rejected.join(", "),
                said,
            }),
        }
    }

    /// Before version 2.41, Git cannot say what it would change. The second time it finds
    /// everything here, and only moves the branches.
    async fn fetch_twice(&self, stage: &Arc<Stage>) -> Result<(), NotFetched> {
        let call = self.fetch(&["--dry-run"]);
        let call = call.variables(stage.variables()).hears(LONGEST);
        match call.run().await {
            Ok(_) => {}
            Err(Failure::Refused { code, said, .. })
                if code == "1" && News::has_rejected(&said) => {}
            Err(error) => return Err(error.into()),
        }
        deliver(stage).await?;
        self.fetch(&[]).run().await?;
        Ok(())
    }

    /// Moves or forgets branches that are still where they were when Git looked.
    async fn change(&self, moved: &[Moved], write: fn(&[Moved]) -> String) -> Result<(), Failure> {
        if moved.is_empty() || self.update(write(moved)).await.is_ok() {
            return Ok(());
        }
        // One of them stopped all others. The user's own Git command can have been faster.
        let now = ["for-each-ref", "--format=%(refname)%00%(objectname)"];
        let now = run(self.folder, &now).await?.text();
        let now: HashMap<&str, &str> = now.lines().filter_map(|it| it.split_once('\0')).collect();
        let mut result = Ok(());
        for one in moved {
            if one.is_untouched(now.get(one.name.as_str()).copied()) {
                result = result.and(self.update(write(slice::from_ref(one))).await);
            }
        }
        result
    }

    async fn update(&self, changes: String) -> Result<(), Failure> {
        let update = ["update-ref", "--stdin", "-z", "-m", REASON];
        let update = self.call(&update, SHORT_LIMIT).input(changes);
        update.run().await.map(drop)
    }
}

async fn deliver(stage: &Arc<Stage>) -> std::io::Result<()> {
    let stage = Arc::clone(stage);
    blocking(move || stage.deliver()).await
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> std::io::Result<T> {
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_else(|error| Err(std::io::Error::other(error)))
}

async fn can_plan() -> bool {
    static VERSION: OnceCell<bool> = OnceCell::const_new();
    let ask = async {
        let version = run("/", &["--version"]).await;
        version.is_ok_and(|version| News::is_told_by(&version.text()))
    };
    *VERSION.get_or_init(|| ask).await
}

/// Where helpers that know passwords find the user's session on Linux. Without an address they
/// would start a session of their own, which can open a window. `None` if there is nothing to change.
async fn bus() -> Option<OsString> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let of = |name| std::env::var_os(name);
    let runtime = of("XDG_RUNTIME_DIR").map(PathBuf::from);
    let own = format!("/run/user/{}", rustix::process::getuid().as_raw());
    let places = runtime.into_iter().chain([own.into()]);
    bus_among(of("DBUS_SESSION_BUS_ADDRESS"), places)
}

fn bus_among(
    address: Option<OsString>,
    places: impl IntoIterator<Item = PathBuf>,
) -> Option<OsString> {
    let address = address.unwrap_or_default();
    let address = address.to_string_lossy();
    let address = address.trim();
    if !address.is_empty() && !address.starts_with("autolaunch:") {
        return None;
    }
    let mut sockets = places.into_iter().map(|place| place.join("bus"));
    let socket = sockets.find(|socket| socket.is_absolute() && socket.exists());
    let mut address = OsString::from("unix:path=");
    address.push(socket.unwrap_or_else(|| "/dev/null".into()));
    Some(address)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::git;
    use crate::adapters::git::tests::commands;

    /// Where others work, the shared repository, and the user's copy of it.
    struct World {
        base: TestFolder,
    }

    impl World {
        async fn new() -> Self {
            let world = Self {
                base: TestFolder::new(),
            };
            let base = world.path("");
            commands(
                &base,
                &["init -q --bare -b main shared", "init -q -b main work"],
            )
            .await;
            let first = [
                "commit -q --allow-empty -m a",
                "branch gone",
                "branch forced",
            ];
            world.others(&first).await;
            let start = ["remote add origin ../shared", "push -q origin --all"];
            world.others(&start).await;
            commands(&base, &["clone -q shared copy"]).await;
            world
        }

        fn path(&self, below: &str) -> String {
            self.base.0.join(below).to_str().unwrap().to_owned()
        }

        async fn others(&self, does: &[&str]) {
            commands(&self.path("work"), does).await;
        }

        async fn publish(&self, file: &str) {
            fs::write(self.base.0.join("work").join(file), file).unwrap();
            let commit = format!("commit -q -m {file}");
            self.others(&["add .", &commit, "push -q origin --all --force"])
                .await;
        }

        async fn at(&self, place: &str, name: &str) -> Option<String> {
            // Without its folder, Git does not want to use the shared one.
            let own = match place {
                "shared" => self.path(place),
                place => self.path(&format!("{place}/.git")),
            };
            let own = format!("--git-dir={own}");
            let ask = [&own, "rev-parse", "--verify", "--quiet", name];
            git("/", &ask).await
        }

        /// Whether the copy has these branches of the shared repository as they are now.
        async fn agrees(&self, names: &[&str]) {
            for name in names {
                let here = self
                    .at("copy", &format!("refs/remotes/origin/{name}"))
                    .await;
                let there = self.at("shared", &format!("refs/heads/{name}")).await;
                assert_eq!(here, there, "{name}");
            }
            let check = ["fsck", "--connectivity-only"];
            assert!(git(&self.path("copy"), &check).await.is_some());
            let objects = fs::read_dir(self.base.0.join("copy/.git/objects")).unwrap();
            let names = objects.map(|entry| entry.unwrap().file_name());
            let mut left = names.filter(|name| name.to_string_lossy().starts_with("tmp_"));
            assert_eq!(left.next(), None);
        }

        async fn repository(&self) -> (String, Arc<Stage>) {
            let objects = self.base.0.join("copy/.git/objects");
            (self.path("copy"), Arc::new(Stage::new(objects).unwrap()))
        }
    }

    #[tokio::test]
    async fn gets_new_moved_and_deleted_branches() {
        let world = World::new().await;
        world.publish("b").await;
        let changes = [
            "branch -f forced main",
            "branch fresh/one",
            "tag v1",
            "push -q origin --all",
            "push -q origin v1",
            "push -q origin --delete gone",
            "branch -q -D gone",
        ];
        world.others(&changes).await;
        world
            .others(&["branch gone/below", "push -q origin gone/below"])
            .await;
        fetch(&world.path("copy")).await.unwrap();
        let names = ["main", "forced", "fresh/one", "gone", "gone/below"];
        world.agrees(&names).await;
        assert!(world.at("copy", "refs/tags/v1").await.is_some());
        let log = ["reflog", "show", "refs/remotes/origin/main"];
        let log = git(&world.path("copy"), &log).await.unwrap();
        assert!(log.contains("fetch origin --prune (paseo background fetch)"));
        assert!(!world.base.0.join("copy/.git/FETCH_HEAD").exists());
        // Nothing is new now.
        fetch(&world.path("copy")).await.unwrap();
        world.agrees(&names).await;
    }

    #[tokio::test]
    async fn older_versions_of_git_get_the_same() {
        let world = World::new().await;
        world.publish("b").await;
        world.others(&["push -q origin --delete gone"]).await;
        let (folder, stage) = world.repository().await;
        let repository = Repository {
            folder: &folder,
            bus: None,
        };
        repository.fetch_twice(&stage).await.unwrap();
        drop(stage);
        world.agrees(&["main", "gone"]).await;
    }

    #[tokio::test]
    async fn a_rejected_branch_does_not_stop_the_others() {
        let world = World::new().await;
        let only_forward = "config remote.origin.fetch refs/heads/*:refs/remotes/origin/*";
        commands(&world.path("copy"), &[only_forward]).await;
        world.publish("b").await;
        world.others(&["switch -q forced"]).await;
        world.publish("c").await;
        fetch(&world.path("copy")).await.unwrap();
        world.others(&["reset -q --hard HEAD~1"]).await;
        world.publish("d").await;
        world.others(&["switch -q main"]).await;
        world.publish("e").await;
        let error = fetch(&world.path("copy")).await.unwrap_err();
        let NotFetched::Rejected { names, .. } = &error else {
            panic!("{error}");
        };
        assert_eq!(names, "refs/remotes/origin/forced");
        world.agrees(&["main"]).await;
    }

    #[tokio::test]
    async fn a_locked_branch_does_not_stop_the_others() {
        let world = World::new().await;
        world.publish("b").await;
        world
            .others(&["branch -f forced main", "push -q origin --all"])
            .await;
        let before = world.at("copy", "refs/remotes/origin/forced").await;
        let lock = world
            .base
            .0
            .join("copy/.git/refs/remotes/origin/forced.lock");
        fs::write(&lock, "").unwrap();
        assert!(fetch(&world.path("copy")).await.is_err());
        fs::remove_file(lock).unwrap();
        world.agrees(&["main"]).await;
        let after = world.at("copy", "refs/remotes/origin/forced").await;
        assert_eq!(after, before);
    }

    #[tokio::test]
    async fn a_download_that_breaks_off_leaves_nothing() {
        let world = World::new().await;
        let much: Vec<u8> = (0..1_000_000).map(|_| rand::random()).collect();
        fs::write(world.base.0.join("work/much"), much).unwrap();
        world.publish("b").await;
        let before = world.at("copy", "refs/remotes/origin/main").await;
        // The other side cannot read this one to the end.
        let id = world.at("shared", "main:much").await.unwrap();
        let object = format!("shared/objects/{}/{}", &id[..2], &id[2..]);
        let object = world.base.0.join(object);
        let half = fs::read(&object).unwrap()[..500_000].to_vec();
        fs::remove_file(&object).unwrap();
        fs::write(object, half).unwrap();
        let count = || {
            fs::read_dir(world.base.0.join("copy/.git/objects/pack"))
                .unwrap()
                .count()
        };
        let packs = count();
        let error = fetch(&world.path("copy")).await.unwrap_err();
        assert!(!error.to_string().contains("timed out"), "{error}");
        assert_eq!(count(), packs);
        let after = world.at("copy", "refs/remotes/origin/main").await;
        assert_eq!(after, before);
    }

    #[tokio::test]
    async fn works_in_a_worktree_and_with_an_odd_path() {
        let world = World::new().await;
        let odd = "clone -q shared a:b\"c";
        commands(&world.path(""), &[odd]).await;
        let add = format!("worktree add -q -b side {}", world.path("side"));
        commands(&world.path("a:b\"c"), &[&add]).await;
        world.publish("b").await;
        fetch(&world.path("side")).await.unwrap();
        let there = world.at("shared", "refs/heads/main").await;
        assert!(there.is_some());
        let here = world.at("a:b\"c", "refs/remotes/origin/main").await;
        assert_eq!(here, there);
    }

    #[test]
    fn helpers_find_the_session_of_the_user() {
        let base = TestFolder::new();
        let with = base.0.join("with");
        fs::create_dir(&with).unwrap();
        fs::write(with.join("bus"), "").unwrap();
        let address = |given: &str, place: &Path| {
            let found = bus_among(Some(given.into()), [place.to_owned()]);
            found.map(|found| found.into_string().unwrap())
        };
        assert_eq!(address("unix:path=/x", &with), None);
        let there = Some(format!("unix:path={}/bus", with.display()));
        assert_eq!(address("", &with), there);
        assert_eq!(address(" autolaunch:", &with), there);
        let nowhere = Some("unix:path=/dev/null".to_owned());
        assert_eq!(address("", &base.0), nowhere);
    }
}
