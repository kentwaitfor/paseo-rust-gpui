//! Lives in a tree while a daemon answers.

use std::collections::BTreeMap;

use paseo_files::{
    Answer, Change, Entry, Folders, Kind, Link, Preferences, Request, Row, Sort, Target, Tree, Wish,
};

/// A folder on a disk, and somebody who looks at it.
struct World {
    tree: Tree,
    folders: Folders,
    disk: BTreeMap<String, Vec<Entry>>,
    waiting: Vec<(Request, String)>,
    asked: Vec<String>,
    heard: Vec<Wish>,
}

fn entry(path: &str) -> Entry {
    let kind = match path.strip_suffix('/') {
        Some(_) => Kind::Folder,
        None => Kind::File,
    };
    let path = path.trim_end_matches('/');
    Entry {
        name: path.rsplit('/').next().unwrap_or(path).into(),
        path: path.into(),
        kind,
        size: 0,
        modified: 0,
    }
}

impl World {
    /// Paths of folders end with a `/`.
    fn new(paths: &[&str], open: &[&str], preferences: Preferences) -> Self {
        let mut disk = BTreeMap::from([(".".to_owned(), vec![])]);
        for path in paths {
            let entry = entry(path);
            if entry.kind == Kind::Folder {
                disk.entry(entry.path.clone()).or_default();
            }
            let folder = paseo_files::parent(&entry.path).to_owned();
            disk.entry(folder).or_default().push(entry);
        }
        Self {
            tree: Tree::new(open.iter().map(|path| (*path).to_owned()), preferences),
            folders: Folders::default(),
            disk,
            waiting: vec![],
            asked: vec![],
            heard: vec![],
        }
    }

    fn online(paths: &[&str], open: &[&str]) -> Self {
        let mut world = Self::new(paths, open, Preferences::default());
        world.tree.tell_link(Link::Online);
        world.settle();
        world.asked.clear();
        world.heard.clear();
        world
    }

    fn hear(&mut self) {
        for wish in self.tree.take_wishes() {
            match wish {
                Wish::List { request, folder } => {
                    self.asked.push(folder.clone());
                    self.folders.loading = Some(folder.clone());
                    self.folders.problem = None;
                    self.tree.tell(self.folders.clone());
                    self.waiting.push((request, folder));
                }
                Wish::ForgetAllBut(kept) => {
                    self.folders.known.retain(|path, _| kept.contains(path));
                    self.folders.loading = None;
                    self.tree.tell(self.folders.clone());
                    for (request, _) in std::mem::take(&mut self.waiting) {
                        self.tree.listed(request, &Answer::Outdated);
                    }
                }
                other => self.heard.push(other),
            }
        }
    }

    fn answer(&mut self) {
        let (request, folder) = self.waiting.remove(0);
        self.folders.loading = None;
        let answer = match self.disk.get(&folder) {
            Some(entries) => {
                let listing: paseo_files::Listing = entries.clone().into();
                self.folders.known.insert(folder, listing.clone());
                Answer::Listed(listing)
            }
            None => {
                self.folders.problem = Some(format!("no {folder}"));
                Answer::Failed
            }
        };
        self.tree.tell(self.folders.clone());
        self.tree.listed(request, &answer);
    }

    fn settle(&mut self) {
        self.hear();
        while !self.waiting.is_empty() {
            self.answer();
            self.hear();
        }
    }

    fn shown(&self) -> Vec<String> {
        let rows = self.tree.rows();
        let lines = rows.iter().map(|row| match row {
            Row::Entry { entry, depth } => format!("{}{}", "  ".repeat(*depth), entry.name),
            Row::Edit { depth, .. } => format!("{}?", "  ".repeat(*depth)),
        });
        lines.collect()
    }
}

const PROJECT: [&str; 8] = [
    "b.md",
    "src/",
    "A.md",
    ".git/",
    ".git/config",
    "src/lib/",
    "src/main.rs",
    "src/lib/deep.rs",
];

#[test]
fn folders_come_first_and_open_below_their_row() {
    let mut world = World::online(&PROJECT, &["."]);
    assert_eq!(world.shown(), [".git", "src", "A.md", "b.md"]);
    world.tree.toggle("src");
    world.settle();
    assert_eq!(world.asked, ["src"]);
    assert_eq!(world.heard, [Wish::KeepOpen]);
    let shown = [".git", "src", "  lib", "  main.rs", "A.md", "b.md"];
    assert_eq!(world.shown(), shown);
    world.tree.toggle("src");
    world.tree.toggle("src");
    world.settle();
    assert_eq!(world.asked, ["src"], "it is known by now");
    assert_eq!(world.shown(), shown);
    world.tree.toggle_hidden();
    assert_eq!(world.shown(), &shown[1..]);
}

#[test]
fn files_can_also_have_the_order_of_their_age_and_size() {
    let mut world = World::new(&["a", "b", "c", "d/"], &[], Preferences::default());
    let root = world.disk.get_mut(".").expect("the workspace");
    for (entry, (size, modified)) in root.iter_mut().zip([(1, 5), (2, 9), (2, 7)]) {
        (entry.size, entry.modified) = (size, modified);
    }
    world.tree.tell_link(Link::Online);
    world.settle();
    world.tree.sort_next();
    assert_eq!(world.shown(), ["d", "b", "c", "a"]);
    world.tree.sort_next();
    assert_eq!(world.shown(), ["d", "b", "c", "a"]);
    assert_eq!(world.tree.preferences().sort, Sort::Size);
    world.tree.sort_next();
    assert_eq!(world.shown(), ["d", "a", "b", "c"]);
}

#[test]
fn what_was_open_opens_again_but_only_five_levels() {
    let folders: Vec<String> = (1..=7).map(|depth| "a/".repeat(depth)).collect();
    let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
    let open: Vec<&str> = folders.iter().map(|path| &path[..path.len() - 1]).collect();
    let mut world = World::new(&folders, &open, Preferences::default());
    world.tree.tell_link(Link::Online);
    world.settle();
    assert_eq!(world.asked.len(), 6);
    assert_eq!(world.tree.open().len(), 6);

    let mut world = World::new(&PROJECT, &["src/lib", "gone"], Preferences::default());
    world.tree.tell_link(Link::Online);
    world.settle();
    assert_eq!(
        world.asked,
        ["."],
        "nothing below a closed folder is asked for"
    );
    assert!(!world.tree.is_open("src/lib") && !world.tree.is_open("gone"));
}

#[test]
fn what_a_person_opens_meanwhile_counts_more() {
    let mut world = World::new(&PROJECT, &["src", "src/lib"], Preferences::default());
    world.tree.tell_link(Link::Online);
    world.hear();
    world.answer();
    world.hear();
    assert_eq!(world.asked, [".", "src"]);
    world.tree.toggle("src/lib");
    world.tree.toggle(".git");
    world.settle();
    let open: Vec<_> = world.tree.open().iter().map(String::as_str).collect();
    assert_eq!(open, [".", ".git", "src"]);
}

#[test]
fn hidden_folders_stay_open_until_they_are_seen() {
    let hides = Preferences {
        shows_hidden: false,
        ..Preferences::default()
    };
    let mut world = World::new(&PROJECT, &[".git"], hides);
    world.tree.tell_link(Link::Online);
    world.settle();
    assert_eq!(world.asked, ["."]);
    assert!(world.tree.is_open(".git"));
    world.tree.toggle_hidden();
    world.settle();
    assert_eq!(world.shown(), [".git", "  config", "src", "A.md", "b.md"]);
}

#[test]
fn a_refresh_forgets_closed_folders() {
    let mut world = World::online(&PROJECT, &["src"]);
    world.tree.toggle("src/lib");
    world.tree.toggle("src/lib");
    world.settle();
    world.asked.clear();
    world.tree.refresh();
    assert!(world.tree.is_refreshing());
    world.settle();
    assert_eq!(world.asked, [".", "src"]);
    assert!(!world.folders.known.contains_key("src/lib"));
    assert!(!world.tree.is_refreshing());
    assert!(world.heard.contains(&Wish::SearchAgain));
}

#[test]
fn a_file_is_shown_with_all_above_it() {
    let mut world = World::online(&PROJECT, &[]);
    world.tree.toggle_hidden();
    world.tree.reveal(Target::Entry("src/lib/deep.rs".into()));
    world.settle();
    assert_eq!(world.asked, [".", "src", "src/lib"]);
    assert_eq!(world.tree.selected(), Some("src/lib/deep.rs"));
    let rows = world.tree.rows();
    assert_eq!(world.tree.take_goal(&rows), Some(2));
    assert_eq!(world.tree.take_goal(&rows), None);
    world.heard.clear();

    world.tree.reveal(Target::Entry(".git/config".into()));
    world.settle();
    assert!(world.tree.preferences().shows_hidden);
    assert!(world.heard.contains(&Wish::EndSearch));

    for gone in ["src/gone", "gone/file"] {
        world.heard.clear();
        world.tree.reveal(Target::Entry(gone.into()));
        world.settle();
        let complaint = Wish::Complain("File not found in Files".into());
        assert_eq!(world.heard.last(), Some(&complaint));
        assert_eq!(world.tree.selected(), Some(".git/config"));
    }
}

#[test]
fn a_new_name_is_written_in_the_tree() {
    let mut world = World::online(&PROJECT, &[]);
    world.tree.create_in("src", Kind::File);
    world.settle();
    let shown = [".git", "src", "  ?", "  lib", "  main.rs", "A.md", "b.md"];
    assert_eq!(world.shown(), shown);
    world.heard.clear();
    world.tree.finish_edit("  ");
    assert_eq!(world.tree.edit(), None);
    assert_eq!(world.tree.take_wishes(), []);

    world.tree.create_in(".", Kind::File);
    assert_eq!(world.shown()[0], "?");
    world.tree.finish_edit(" new.rs ");
    world.settle();
    let change = Change::Create {
        folder: ".".into(),
        name: "new.rs".into(),
        kind: Kind::File,
    };
    assert_eq!(world.heard.last(), Some(&Wish::Change(change.clone())));
    world.tree.changed(&change, Ok("new.rs"));
    assert_eq!(world.tree.take_wishes(), [Wish::Open("new.rs".into())]);
    assert_eq!(world.tree.selected(), Some("new.rs"));
    world.tree.changed(&change, Err(None));
    let complaint = Wish::Complain("Failed to create entry".into());
    assert_eq!(world.tree.take_wishes(), [complaint]);
}

#[test]
fn a_renamed_folder_stays_open() {
    let mut world = World::online(&PROJECT, &["src", "src/lib"]);
    world.tree.select("src/lib/deep.rs");
    world.tree.rename("src", Kind::Folder);
    assert_eq!(world.shown()[1], "?");
    world.tree.finish_edit("src");
    assert_eq!(world.tree.take_wishes(), [], "it is the same name");
    world.tree.rename("src", Kind::Folder);
    world.tree.finish_edit("code");
    let [Wish::Change(change)] = &world.tree.take_wishes()[..] else {
        panic!("it has to be renamed");
    };
    world.tree.changed(change, Ok("code"));
    let open: Vec<_> = world.tree.open().iter().map(String::as_str).collect();
    assert_eq!(open, [".", "code", "code/lib"]);
    assert_eq!(world.tree.selected(), Some("code/lib/deep.rs"));
    world.hear();
    assert_eq!(world.asked, ["code", "code/lib"]);
    assert!(!world.heard.iter().any(|wish| matches!(wish, Wish::Open(_))));
}

#[test]
fn a_problem_takes_the_place_of_the_tree() {
    let mut world = World::new(&PROJECT, &[], Preferences::default());
    assert!(world.tree.is_starting());
    world.tree.tell_link(Link::Offline);
    assert_eq!(world.tree.problem(), Some("Host disconnected"));
    let root = world.disk.remove(".").expect("the workspace");
    world.tree.tell_link(Link::Online);
    assert!(world.tree.problem().is_none());
    world.settle();
    assert_eq!(world.tree.problem(), Some("no ."));
    assert!(!world.tree.can_go_back());
    world.disk.insert(".".into(), root);
    world.tree.retry();
    world.settle();
    assert_eq!(world.tree.problem(), None);

    world.disk.remove("src");
    world.tree.select("src");
    world.tree.toggle("src");
    world.settle();
    assert!(world.tree.can_go_back());
    world.tree.go_back();
    world.settle();
    assert_eq!((world.tree.problem(), world.tree.selected()), (None, None));
}

#[test]
fn a_deep_tree_takes_no_deep_stack() {
    let mut open = vec![];
    let mut folders = Folders::default();
    let mut above = ".".to_owned();
    for at in 0..10_000 {
        let own = format!("folder-{at}");
        let listing = vec![entry(&format!("{own}/"))];
        folders.known.insert(above, listing.into());
        open.push(own.clone());
        above = own;
    }
    let mut tree = Tree::new(open, Preferences::default());
    tree.tell(folders);
    assert_eq!(tree.rows().len(), 10_000);
}
