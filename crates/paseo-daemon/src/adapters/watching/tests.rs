use std::fs;

use super::*;
use crate::adapters::files::TestFolder;

const LONG: Duration = Duration::from_secs(20);

/// Both ways to keep track of a folder work on every system, so both are tested on every system.
#[derive(Debug, Clone, Copy)]
enum Way {
    Inventory,
    Folders,
}

const BOTH: [Way; 2] = [Way::Inventory, Way::Folders];

struct Test {
    folder: TestFolder,
    watch: Option<Watch>,
    told: IndexMap<PathBuf, ChangeKind>,
}

impl Test {
    /// Watches a folder with these files.
    async fn new(way: Way, files: &[&str], ignored: &[&str]) -> Self {
        let folder = TestFolder::new();
        for file in files {
            write(&folder.0.join(file));
        }
        // Otherwise the system may still tell how the folder was made.
        tokio::time::sleep(Duration::from_millis(300)).await;
        let watch = start(way, &folder.0, ignored, usize::MAX).await;
        Self {
            watch: Some(watch.unwrap()),
            folder,
            told: IndexMap::new(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.0.join(name)
    }

    fn write(&self, name: &str) {
        write(&self.path(name));
    }

    /// Waits until the last thing that was told about a path is this.
    async fn until(&mut self, name: &str, kind: ChangeKind) {
        let path = self.path(name);
        let watch = self.watch.as_ref().unwrap();
        let wait = async {
            while self.told.get(&path) != Some(&kind) {
                let changes = watch.next().await.unwrap().unwrap();
                self.told
                    .extend(changes.into_iter().map(|change| (change.path, change.kind)));
            }
        };
        let came = tokio::time::timeout(LONG, wait).await;
        assert!(came.is_ok(), "{name} {kind:?} is not in {:?}", self.told);
    }

    fn told(&self, name: &str) -> Option<ChangeKind> {
        self.told.get(&self.path(name)).copied()
    }

    async fn ignore(&self, names: &[&str]) {
        let paths = names.iter().map(|name| self.path(name));
        self.watch.as_ref().unwrap().ignore(paths).await.unwrap();
    }
}

fn write(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "1").unwrap();
}

async fn start(way: Way, root: &Path, ignored: &[&str], limit: usize) -> Result<Watch, WatchError> {
    let shared = Arc::new(Shared::new(root, Precision::Exact));
    shared.ignore(ignored.iter().map(|name| root.join(name)));
    let mut watch = Watch {
        shared: Arc::clone(&shared),
        source: None,
    };
    let follower = match way {
        Way::Inventory => {
            let make = move |shared: Arc<Shared>, news: mpsc::Sender<Message>| {
                let mut watcher = alone(news)?;
                watcher.watch(&shared.root, RecursiveMode::Recursive)?;
                Ok(Inventory::new(shared, watcher, limit))
            };
            follow(shared, make).await?
        }
        Way::Folders => {
            let make = move |shared, news| {
                // Where this is not used, the system starts over for all of them after each change.
                let together = match cfg!(target_os = "macos") {
                    true => Together::new(),
                    false => Together::of_the_daemon(),
                };
                Ok(Folders::new(shared, together?.join(news), limit))
            };
            follow(shared, make).await?
        }
    };
    watch.source = Some(Source::Follower(follower));
    Ok(watch)
}

use ChangeKind::{Created, Deleted, Updated};

#[tokio::test]
async fn tells_what_was_made_and_deleted() {
    for way in BOTH {
        let mut test = Test::new(way, &["a/b/old", "a/b/kept"], &[]).await;
        test.write("a/b/new");
        test.until("a/b/new", Created).await;
        fs::remove_file(test.path("a/b/old")).unwrap();
        test.until("a/b/old", Deleted).await;
        assert_eq!(test.told("a/b/kept").filter(|kind| *kind == Deleted), None);
    }
}

#[tokio::test]
async fn follows_a_file_that_is_replaced() {
    for way in BOTH {
        let mut test = Test::new(way, &["target"], &[]).await;
        test.write("next");
        fs::rename(test.path("next"), test.path("target")).unwrap();
        test.until("target", Created).await;
        test.told.clear();
        fs::write(test.path("target"), "again").unwrap();
        let path = test.path("target");
        let wait = async {
            loop {
                let changes = test.watch.as_ref().unwrap().next().await.unwrap().unwrap();
                if changes.iter().any(|change| change.path == path) {
                    return;
                }
            }
        };
        tokio::time::timeout(LONG, wait).await.unwrap();
    }
}

#[tokio::test]
async fn tells_of_files_in_new_folders() {
    for way in BOTH {
        let mut test = Test::new(way, &[], &[]).await;
        test.write("new/deep/first");
        test.until("new/deep/first", Created).await;
        test.write("new/deep/second");
        test.until("new/deep/second", Created).await;
    }
}

#[tokio::test]
async fn tells_of_files_that_came_or_went_with_their_folder() {
    for way in BOTH {
        let outside = TestFolder::new();
        write(&outside.0.join("ready/deep/file"));
        let mut test = Test::new(way, &["here"], &[]).await;
        fs::rename(outside.0.join("ready"), test.path("ready")).unwrap();
        test.until("ready/deep/file", Created).await;
        // It is watched from now on.
        test.write("ready/deep/other");
        test.until("ready/deep/other", Created).await;
        fs::remove_dir_all(test.path("ready")).unwrap();
        test.until("ready", Deleted).await;
        test.until("ready/deep", Deleted).await;
    }
}

#[tokio::test]
async fn follows_a_folder_that_is_made_again() {
    for way in BOTH {
        let mut test = Test::new(way, &["folder/deep/0"], &[]).await;
        for round in 1..20 {
            fs::remove_dir_all(test.path("folder")).unwrap();
            test.write(&format!("folder/deep/{round}"));
            test.until(&format!("folder/deep/{round}"), Created).await;
        }
        test.write("folder/deep/last");
        test.until("folder/deep/last", Created).await;
    }
}

#[tokio::test]
async fn watches_a_folder_through_a_link() {
    let real = TestFolder::new();
    write(&real.0.join("deep/old"));
    let links = TestFolder::new();
    let link = links.0.join("link");
    std::os::unix::fs::symlink(&real.0, &link).unwrap();
    for precision in [Precision::Exact, Precision::Changes] {
        let watch = watch(&link, [], precision).await.unwrap();
        let name = format!("deep/{precision:?}");
        write(&real.0.join(&name));
        let wait = async {
            loop {
                let changes = watch.next().await.unwrap().unwrap();
                if changes.iter().any(|change| change.path == link.join(&name)) {
                    return;
                }
            }
        };
        let came = tokio::time::timeout(LONG, wait).await;
        assert!(came.is_ok(), "{precision:?}");
    }
}

#[tokio::test]
async fn says_nothing_about_ignored_folders() {
    for way in BOTH {
        let mut test = Test::new(way, &["out/0", "out-of-it/0"], &["out"]).await;
        test.write("out/1");
        test.write("out-of-it/1");
        test.until("out-of-it/1", Created).await;
        assert_eq!(test.told("out/1"), None);

        test.ignore(&["out-of-it"]).await;
        test.write("out-of-it/2");
        test.write("out/2");
        test.until("out/2", Created).await;
        assert_eq!(test.told("out-of-it/2"), None);
    }
}

#[tokio::test]
async fn hears_of_every_file_in_a_burst() {
    for way in BOTH {
        let mut test = Test::new(way, &["here"], &[]).await;
        let names: Vec<_> = (0..1_000)
            .map(|n| format!("folder-{}/{n}", n % 7))
            .collect();
        for name in &names {
            test.write(name);
        }
        for name in &names {
            test.until(name, Created).await;
        }
        for folder in 0..7 {
            fs::remove_dir_all(test.path(&format!("folder-{folder}"))).unwrap();
        }
        for folder in 0..7 {
            test.until(&format!("folder-{folder}"), Deleted).await;
        }
        test.write("folder-0/after");
        test.until("folder-0/after", Created).await;
    }
}

#[tokio::test]
async fn has_a_limit() {
    for way in BOTH {
        let folder = TestFolder::new();
        for name in ["a/1", "b/1", "c/1"] {
            write(&folder.0.join(name));
        }
        let error = start(way, &folder.0, &[], 3).await.err().unwrap();
        let root = folder.0.clone();
        match way {
            Way::Inventory => assert_eq!(error, WatchError::TooLarge { root, limit: 3 }),
            Way::Folders => assert_eq!(
                error.to_string(),
                format!(
                    "Recursive file observation exceeded 3 directories under {}",
                    root.display()
                )
            ),
        }
        assert!(
            start(way, &folder.0, &["b", "c"], 3).await.is_ok(),
            "{way:?}"
        );
    }
}

#[tokio::test]
async fn ends_when_nobody_listens() {
    for way in BOTH {
        let mut test = Test::new(way, &["here"], &[]).await;
        let shared = Arc::downgrade(&test.watch.as_ref().unwrap().shared);
        fs::remove_dir_all(&test.folder.0).unwrap();
        test.watch = None;
        let wait = async {
            while shared.upgrade().is_some() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(LONG, wait).await.unwrap();
    }
}

#[test]
fn a_look_at_everything_finds_what_no_event_told() {
    let folder = TestFolder::new();
    let path = |name: &str| folder.0.join(name);
    for name in ["a/old", "b/deep/old", "kept"] {
        write(&path(name));
    }
    let shared = Arc::new(Shared::new(&folder.0, Precision::Exact));
    // This one watches nothing.
    let watcher = watcher(|_| {}).unwrap();
    let mut inventory = Inventory::new(Arc::clone(&shared), watcher, 100);
    inventory.look(true).unwrap();
    fs::remove_file(path("a/old")).unwrap();
    fs::remove_dir_all(path("b")).unwrap();
    write(&path("c/new"));
    inventory.look(false).unwrap();
    let mut told: Vec<_> = shared.state().changes.drain(..).collect();
    told.sort_by(|one, other| one.0.cmp(&other.0));
    let want = [
        ("a/old", Deleted),
        ("b", Deleted),
        ("b/deep", Deleted),
        ("b/deep/old", Deleted),
        ("c/new", Created),
    ];
    assert_eq!(told, want.map(|(name, kind)| (path(name), kind)));
    assert_eq!(inventory.count(), 5, "3 folders and 2 files");
}

#[tokio::test]
async fn tells_only_that_something_changed() {
    let folder = TestFolder::new();
    let watch = watch(&folder.0, [], Precision::Changes).await.unwrap();
    write(&folder.0.join("new"));
    let changes = tokio::time::timeout(LONG, watch.next()).await.unwrap();
    let changes = changes.unwrap().unwrap();
    assert!(changes.iter().all(|change| change.kind == Updated));
}

#[tokio::test]
async fn watches_only_folders() {
    let folder = TestFolder::new();
    let file = folder.0.join("file");
    let missing = watch(&file, [], Precision::Exact).await.err().unwrap();
    assert!(matches!(missing, WatchError::Failed(_)));
    write(&file);
    let error = watch(&file, [], Precision::Exact).await.err().unwrap();
    assert_eq!(error, WatchError::NotAFolder(file));
}

#[tokio::test]
async fn tells_of_an_error_once_and_then_nothing() {
    let folder = TestFolder::new();
    let watch = watch(&folder.0, [], Precision::Exact).await.unwrap();
    watch.shared.add(&folder.0.join("a"), Created);
    watch.shared.take(Err(notify::Error::generic("lost")));
    let Some(Err(WatchError::Failed(error))) = watch.next().await else {
        panic!("no error");
    };
    assert!(error.contains("lost"), "{error}");
    watch.shared.add(&folder.0.join("b"), Created);
    assert_eq!(watch.next().await, None);
    watch.ignore([]).await.unwrap();
}

#[test]
fn changes_of_one_path_become_one() {
    let cases = [
        (None, Deleted, Deleted),
        (Some(Created), Updated, Created),
        (Some(Created), Deleted, Updated),
        (Some(Deleted), Created, Updated),
        (Some(Updated), Deleted, Deleted),
        (Some(Updated), Created, Created),
    ];
    for (before, next, both) in cases {
        assert_eq!(merged(before, next), both, "{before:?} and {next:?}");
    }
}
