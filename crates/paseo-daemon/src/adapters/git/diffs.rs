//! What is different between two states of a repository, file by file.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::Path;

use paseo_core::git::{Change, Entry, Hunk, NotCounted, OtherBase, path_of, sections};
use paseo_core::names::by_language;

use super::command::{Call, Failure, LONGEST, Printed, run};

mod base;
mod colors;
mod identities;
mod index;
mod sources;
mod whole;

pub use base::{base, commit as named_commit};
#[cfg(test)]
pub use colors::Run;
pub use colors::Runs;
pub use identities::{Rules, rules};
use index::PrivateIndex;
use sources::Sources;
pub use whole::whole;

/// What Git calls a folder without files.
const NOTHING: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// How many files one command prints.
const AT_ONCE: usize = 64;
/// The patch of a larger file is not shown.
pub const LARGEST_FILE: usize = 1024 * 1024;
/// Nothing is shown of the files after this much.
pub const LARGEST_DIFF: usize = 2 * 1024 * 1024;
/// Only the list is shown if there are more files.
pub const MOST_FILES: usize = 10_000;
/// How much of a file tells whether it is text.
const START: u64 = 16 * 1024;

const PATCH: [&str; 9] = [
    "-c",
    "diff.suppressBlankEmpty=false",
    "diff",
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "-M",
];

#[derive(Debug, thiserror::Error)]
pub enum Unread {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{0}")]
    NoRepository(&'static str),
    #[error("Revision not found: {0}")]
    NoRevision(String),
    #[error("Comparison base is unavailable")]
    NothingToCompareWith,
    #[error("Base ref not found: {0}")]
    NoBase(String),
    #[error("Base branch not found: {0}")]
    NoBaseBranch(String),
    #[error(transparent)]
    OtherBase(#[from] OtherBase),
    #[error(transparent)]
    NotCounted(#[from] NotCounted),
    #[error(transparent)]
    Git(#[from] Failure),
    #[error(transparent)]
    System(#[from] std::io::Error),
}

/// The state that changes are counted from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum From {
    Nothing,
    /// What the user has added for the next commit.
    Index,
    Commit(String),
    /// Where the new side left this one.
    Split(String),
}

/// The state that is shown.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum To {
    Commit(String),
    /// What the user has added for the next commit.
    Index,
    /// The files in the folder, saved or not.
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sides {
    pub from: From,
    pub to: To,
    pub are_spaces_ignored: bool,
}

/// What the names of the two sides stood for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    pub from: String,
    /// For the files in the folder, this is the last commit.
    pub to: String,
    /// Empty if nobody asked for it or if there is none.
    pub split: String,
}

/// The files that are different on the two sides.
pub struct Comparison {
    root: String,
    pub places: Places,
    /// What the changes are counted from.
    base: String,
    /// `None` for the files in the folder.
    head: Option<String>,
    has_colors: bool,
    /// The files whose lines somebody will ask for. Empty for all.
    selected: Vec<bool>,
    args: Vec<String>,
    index: Option<PrivateIndex>,
    files: Vec<Listed>,
    patches: HashMap<usize, Printed>,
    sources: Sources,
}

struct Listed {
    entry: Entry,
    /// The size of a file that Git does not know yet.
    unknown: Option<u64>,
}

/// The changed lines of a file with their colors.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Body {
    pub hunks: Vec<(Hunk, Runs)>,
    /// How long the patch is, in bytes.
    pub size: usize,
}

/// The folder that a repository is checked out in.
pub async fn root(folder: &str) -> Result<String, Unread> {
    let find = Call::new(folder, &["rev-parse", "--show-toplevel"]);
    let found = find.run().await.map_err(|error| match error {
        Failure::Refused { code, .. } if code == "128" => {
            Unread::NoRepository("Not a git repository")
        }
        other => other.into(),
    })?;
    match found.text().trim_end_matches('\n') {
        "" => Err(Unread::NoRepository("Git returned no working tree root")),
        root => Ok(root.to_owned()),
    }
}

/// What one commit changed in a file, compared with its first parent. `None` if it did not change the
/// file, or if the file is not text.
pub async fn of_commit(
    folder: &str,
    commit: &str,
    path: &str,
) -> Result<Option<(Entry, Option<Body>)>, Unread> {
    let root = root(folder).await?;
    let find = ["rev-list", "--parents", "--max-count=1", "--end-of-options"];
    let found = Call::new(&root, &find).and(&[commit]).run().await?.text();
    let mut found = found.split_whitespace();
    let commit = found
        .next()
        .ok_or_else(|| Unread::NoRevision(commit.to_owned()))?;
    let parent = found.next().map(|parent| From::Commit(parent.to_owned()));
    let sides = Sides {
        from: parent.unwrap_or(From::Nothing),
        to: To::Commit(commit.to_owned()),
        are_spaces_ignored: false,
    };
    let mut comparison = Comparison::new(&root, &sides).await?;
    let mut entries = comparison.entries();
    let place = entries.position(|entry| entry.path == path && entry.is_text);
    drop(entries);
    let Some(place) = place else {
        return Ok(None);
    };
    comparison.files = vec![comparison.files.swap_remove(place)];
    let body = comparison.body(0, LONGEST, LONGEST).await?;
    let entry = comparison.files.swap_remove(0).entry;
    Ok(Some((entry, body)))
}

impl Comparison {
    /// `root` is where the repository is checked out.
    pub async fn new(root: &str, sides: &Sides) -> Result<Self, Unread> {
        let mut index = match sides.from == From::Index || sides.to == To::Index {
            true => Some(PrivateIndex::copy(root).await?),
            false => None,
        };
        let from = match (&sides.from, &index) {
            (From::Commit(name) | From::Split(name), _) => commit(root, name).await?,
            (From::Index, Some(index)) => index.tree(root).await?,
            _ => NOTHING.to_owned(),
        };
        let to = match (&sides.to, &index) {
            (To::Commit(name), _) => commit(root, name).await?,
            (To::Index, Some(index)) => index.tree(root).await?,
            _ => commit(root, "HEAD").await?,
        };
        let mut base = from.clone();
        let mut split = None;
        if matches!(sides.from, From::Split(_)) {
            let last = match sides.to {
                To::Index => commit(root, "HEAD").await?,
                _ => to.clone(),
            };
            if last == NOTHING {
                base = NOTHING.to_owned();
            } else if from != NOTHING {
                split = last_common(root, &from, &last).await?;
                base = split.clone().unwrap_or(base);
            }
        }
        if sides.to == To::Folder && index.is_none() {
            index = PrivateIndex::with_forgotten(root, &base).await?;
        }
        let mut args: Vec<String> = PATCH.map(str::to_owned).into();
        match (&sides.from, &sides.to) {
            (From::Index, _) => {}
            (_, To::Folder) => args.push(base.clone()),
            (_, To::Index) => args.extend(["--cached".to_owned(), base.clone()]),
            (_, To::Commit(_)) => args.extend([base.clone(), to.clone()]),
        }
        let head = (sides.to != To::Folder).then(|| to.clone());
        if sides.are_spaces_ignored {
            args.push("-w".into());
        }
        let mut comparison = Self {
            root: root.to_owned(),
            places: Places {
                from,
                to,
                split: split.unwrap_or_default(),
            },
            base,
            head,
            has_colors: true,
            selected: Vec::new(),
            args,
            index,
            files: Vec::new(),
            patches: HashMap::new(),
            sources: Sources::default(),
        };
        comparison.files = comparison.list(sides.are_spaces_ignored).await?;
        Ok(comparison)
    }

    pub fn without_colors(mut self) -> Self {
        self.has_colors = false;
        self
    }

    /// Reads only the lines of these files, by their place in the list.
    pub fn select(&mut self, selected: Vec<bool>) {
        self.selected = selected;
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.files.iter().map(|file| &file.entry)
    }

    fn git<'a>(&'a self, args: &[&str]) -> Call<'a> {
        let index = self.index.as_ref().map(|index| index.file.as_path());
        Call::new(&self.root, args).index(index)
    }

    fn diff<'a>(&'a self) -> Call<'a> {
        let args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        self.git(&args)
    }

    async fn list(&self, are_spaces_ignored: bool) -> Result<Vec<Listed>, Unread> {
        // Every changed file has to be listed, also one with only other spaces.
        let args = self.args.iter().map(String::as_str);
        let args: Vec<&str> = args.filter(|arg| *arg != "-w").collect();
        let raw = self.git(&args).and(&["--raw", "--no-abbrev", "-z"]);
        let counts = self.diff().and(&["--numstat", "-z"]);
        let (raw, counts) = tokio::try_join!(raw.run(), counts.run())?;
        let (raw, counts) = (
            raw.whole("Diff entry list")?,
            counts.whole("Diff entry list")?,
        );
        let known = Entry::read(&raw, &counts, are_spaces_ignored)?.into_iter();
        let mut files: Vec<Listed> = known
            .map(|entry| Listed {
                entry,
                unknown: None,
            })
            .collect();
        if self.head.is_none() {
            files.extend(self.unknown().await?);
        }
        files.sort_by(|a, b| by_language(&a.entry.path, &b.entry.path));
        Ok(files)
    }

    /// The files that nobody has added to Git yet.
    async fn unknown(&self) -> Result<Vec<Listed>, Unread> {
        let list = self.git(&["ls-files", "--others", "--exclude-standard", "-z"]);
        let list = list.run().await?.text();
        let root = self.root.clone();
        let read = tokio::task::spawn_blocking(move || -> std::io::Result<_> {
            let mut files = Vec::new();
            for path in list.split_terminator('\0') {
                files.extend(inspect(Path::new(&root), path)?);
            }
            Ok(files)
        });
        Ok(read.await.map_err(std::io::Error::other)??)
    }

    /// The changed lines of the file at `place` in the list. `None` if they are longer than `largest` or
    /// than what is `left` for all files together.
    pub async fn body(
        &mut self,
        place: usize,
        largest: usize,
        left: usize,
    ) -> Result<Option<Body>, Unread> {
        let Some(patch) = self.patch(place, largest, left).await? else {
            return Ok(None);
        };
        let size = patch.bytes.len();
        let entry = &self.files[place].entry;
        let patch = patch.text();
        let parts = sections(&patch).filter(|part| path_of(part).as_ref() == Some(&entry.path));
        let hunks: Vec<Hunk> = parts.flat_map(Hunk::read).collect();
        let hunks = self.color(place, hunks).await?;
        Ok(Some(Body { hunks, size }))
    }

    /// What Git prints about the file at `place`, with the same limits.
    async fn patch(
        &mut self,
        place: usize,
        largest: usize,
        left: usize,
    ) -> Result<Option<Printed>, Unread> {
        let file = &self.files[place];
        let patch = match file.unknown {
            // The patch has the whole file.
            Some(size) if size > largest.min(left) as u64 => return Ok(None),
            Some(_) => {
                let compare = self.git(&PATCH[..PATCH.len() - 1]);
                let compare = compare.and(&["--no-index", "--", "/dev/null", &file.entry.path]);
                compare.also_fine(1).at_most(largest).run().await?
            }
            None => match self.patches.remove(&place) {
                Some(patch) => patch,
                None => {
                    self.patches = self.patches_from(place, largest).await?;
                    let patch = self.patches.remove(&place);
                    patch.unwrap_or(Printed {
                        bytes: Vec::new(),
                        is_cut: false,
                    })
                }
            },
        };
        let fits = !patch.is_cut && patch.bytes.len() <= left;
        Ok(fits.then_some(patch))
    }

    async fn color(&mut self, place: usize, hunks: Vec<Hunk>) -> Result<Vec<(Hunk, Runs)>, Unread> {
        let entries: Vec<&Entry> = self.files.iter().map(|file| &file.entry).collect();
        let path = entries[place].path.clone();
        if !self.has_colors || !colors::is_colored(&path, &hunks) {
            let plain = |hunk: Hunk| {
                let runs = vec![None; hunk.lines.len()];
                (hunk, runs)
            };
            return Ok(hunks.into_iter().map(plain).collect());
        }
        let places = sources::Places {
            root: &self.root,
            old: &self.base,
            new: self.head.as_deref(),
        };
        let (old, new) = self.sources.read(&places, &entries, place).await?;
        let work = tokio::task::spawn_blocking(move || {
            let runs = colors::color(&path, &hunks, old.as_deref(), new.as_deref());
            hunks.into_iter().zip(runs).collect()
        });
        Ok(work.await.map_err(std::io::Error::other)?)
    }

    /// The patches of the file at `place` and of the next ones, because one command is much faster than one
    /// for each file.
    async fn patches_from(
        &self,
        place: usize,
        largest: usize,
    ) -> Result<HashMap<usize, Printed>, Unread> {
        let is_renamed = |place: usize| self.files[place].entry.old_path.is_some();
        // Git only sees that a file was renamed if it is asked about both of its names.
        let wanted: Vec<usize> = match is_renamed(place) {
            true => vec![place],
            false => (place..self.files.len())
                .filter(|&place| {
                    let file = &self.files[place];
                    let is_selected = self.selected.get(place).is_none_or(|one| *one);
                    let is_plain = file.unknown.is_none() && !is_renamed(place);
                    is_selected && is_plain && file.entry.is_text
                })
                .take(AT_ONCE)
                .collect(),
        };
        let mut patches = HashMap::new();
        let mut waiting = vec![wanted.as_slice()];
        while let Some(part) = waiting.pop() {
            let paths = part.iter().flat_map(|&place| {
                let entry = &self.files[place].entry;
                entry.old_path.iter().chain([&entry.path])
            });
            let call = match is_renamed(place) {
                true => self.diff().and(&["--diff-filter=RC"]),
                false => self.diff(),
            };
            let call = call.and(&["--patch"]).about(paths.map(String::as_str));
            if let [only] = part {
                patches.insert(*only, call.at_most(largest).run().await?);
                continue;
            }
            let printed = call.at_most(8 * largest).run().await?;
            if printed.is_cut {
                let (first, second) = part.split_at(part.len().div_ceil(2));
                waiting.extend([second, first]);
                continue;
            }
            share(&printed.text(), part, &self.files, largest, &mut patches);
        }
        Ok(patches)
    }
}

/// Gives each file its part of a patch.
fn share(
    printed: &str,
    part: &[usize],
    files: &[Listed],
    largest: usize,
    patches: &mut HashMap<usize, Printed>,
) {
    let places = part
        .iter()
        .map(|&place| (files[place].entry.path.as_str(), place));
    let places: HashMap<&str, usize> = places.collect();
    for section in sections(printed) {
        // Without a path, nothing but the mode of the file changed.
        let place = path_of(section).and_then(|path| places.get(path.as_str()).copied());
        let Some(place) = place else {
            continue;
        };
        let patch = patches.entry(place).or_insert(Printed {
            bytes: Vec::new(),
            is_cut: false,
        });
        patch.bytes.extend_from_slice(section.as_bytes());
        patch.is_cut = patch.bytes.len() > largest;
    }
}

/// What `name` stands for. A repository without a commit has nothing instead of `HEAD`.
async fn commit(root: &str, name: &str) -> Result<String, Unread> {
    let find = ["rev-parse", "--verify", "--end-of-options"];
    let found = Call::new(root, &find).and(&[&format!("{name}^{{commit}}")]);
    match found.run().await {
        Ok(found) => Ok(found.text().trim().to_owned()),
        Err(Failure::Refused { code, .. }) if code == "128" => match name {
            "HEAD" if run(root, &["rev-parse", "--verify", "HEAD"]).await.is_err() => {
                Ok(NOTHING.to_owned())
            }
            name => Err(Unread::NoRevision(name.to_owned())),
        },
        Err(other) => Err(other.into()),
    }
}

/// The last commit that both have.
async fn last_common(root: &str, one: &str, other: &str) -> Result<Option<String>, Unread> {
    let find = Call::new(root, &["merge-base", one, other]).also_fine(1);
    let found = find.run().await?.text().trim().to_owned();
    Ok((!found.is_empty()).then_some(found))
}

/// A file that Git does not know. `None` if it is something else, such as a folder with a repository.
fn inspect(root: &Path, path: &str) -> std::io::Result<Option<Listed>> {
    let whole = root.join(path);
    let found = fs::symlink_metadata(&whole)?;
    let bytes = if found.is_symlink() {
        Some(fs::read_link(&whole)?.into_os_string().into_encoded_bytes())
    } else if !found.is_file() {
        return Ok(None);
    } else if is_binary(&whole)? {
        None
    } else if found.len() > LARGEST_FILE as u64 {
        Some(Vec::new())
    } else {
        Some(fs::read(&whole)?)
    };
    let added = bytes.as_deref().map_or(0, count_lines);
    let entry = Entry {
        path: path.to_owned(),
        old_path: None,
        change: Change::Added,
        is_text: bytes.is_some(),
        added,
        deleted: 0,
        facts: String::new(),
    };
    Ok(Some(Listed {
        entry,
        unknown: Some(found.len()),
    }))
}

fn count_lines(bytes: &[u8]) -> u32 {
    let ends = bytes.iter().filter(|&&byte| byte == b'\n').count();
    let is_open = bytes.last().is_some_and(|&last| last != b'\n');
    u32::try_from(ends + usize::from(is_open)).unwrap_or(u32::MAX)
}

/// Git has not looked at the file yet, so this is Paseo's guess: a zero byte, or many control characters.
fn is_binary(path: &Path) -> std::io::Result<bool> {
    let mut start = Vec::new();
    fs::File::open(path)?.take(START).read_to_end(&mut start)?;
    let odd = start
        .iter()
        .filter(|byte| matches!(byte, 0..7 | 15..32 | 127));
    Ok(start.contains(&0) || odd.count() * 10 > start.len() * 3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    fn sides(from: From, to: To) -> Sides {
        Sides {
            from,
            to,
            are_spaces_ignored: false,
        }
    }

    async fn paths(root: &str, sides: &Sides) -> Vec<String> {
        let comparison = Comparison::new(root, sides).await.unwrap();
        let entries = comparison.entries();
        entries.map(|entry| entry.path.clone()).collect()
    }

    #[tokio::test]
    async fn a_new_repository_has_only_new_files() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        let none = root(path).await.unwrap_err();
        assert_eq!(none.to_string(), "Not a git repository");
        commands(path, &["init -q -b main"]).await;
        fs::write(folder.0.join("a.rs"), "let a = 1;\nlet b").unwrap();
        fs::write(folder.0.join("b"), "\0").unwrap();
        let saved = sides(From::Commit("HEAD".into()), To::Folder);
        let mut comparison = Comparison::new(path, &saved).await.unwrap();
        let entries: Vec<Entry> = comparison.entries().cloned().collect();
        assert_eq!((entries[0].added, entries[0].is_text), (2, true));
        assert_eq!((entries[1].added, entries[1].is_text), (0, false));
        let body = comparison.body(0, LARGEST_FILE, LARGEST_DIFF).await;
        let body = body.unwrap().unwrap();
        assert_eq!(body.hunks[0].0.lines.len(), 3);
        assert!(body.hunks[0].1[1].is_some());
        assert_eq!(comparison.body(0, LARGEST_FILE, 3).await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_branch_is_compared_with_where_it_began() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        let write = |name: &str| fs::write(folder.0.join(name), name).unwrap();
        write("a");
        commands(path, &["init -q -b main", "add .", "commit -q -m a"]).await;
        commands(path, &["switch -q -c side"]).await;
        write("b");
        commands(path, &["add .", "commit -q -m b", "switch -q main"]).await;
        write("c");
        commands(path, &["add .", "commit -q -m c", "switch -q side"]).await;
        write("d");
        let split = From::Split("main".into());
        let head = To::Commit("HEAD".into());
        assert_eq!(
            paths(path, &sides(split.clone(), head.clone())).await,
            ["b"]
        );
        assert_eq!(paths(path, &sides(split, To::Folder)).await, ["b", "d"]);
        let main = From::Commit("main".into());
        assert_eq!(paths(path, &sides(main, head)).await, ["b", "c"]);
        let gone = sides(From::Commit("gone".into()), To::Folder);
        let error = Comparison::new(path, &gone).await.err().unwrap();
        assert_eq!(error.to_string(), "Revision not found: gone");
        let (entry, body) = of_commit(path, "side", "b").await.unwrap().unwrap();
        assert_eq!((entry.added, body.unwrap().hunks.len()), (1, 1));
        assert!(of_commit(path, "side", "a").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_file_that_only_left_the_index_is_not_deleted() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        fs::write(folder.0.join("a"), "a\n").unwrap();
        let all = ["init -q", "add .", "commit -q -m a", "rm -q --cached a"];
        commands(path, &all).await;
        let saved = sides(From::Commit("HEAD".into()), To::Folder);
        assert!(paths(path, &saved).await.is_empty());
        fs::write(folder.0.join("a"), "b\n").unwrap();
        let comparison = Comparison::new(path, &saved).await.unwrap();
        let changes: Vec<Change> = comparison.entries().map(|entry| entry.change).collect();
        assert_eq!(changes, [Change::Modified]);
    }

    #[tokio::test]
    async fn many_long_patches_are_read_in_parts() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        commands(path, &["init -q -b main", "commit -q --allow-empty -m a"]).await;
        for name in 'a'..='j' {
            let length = if name == 'c' { 200 } else { 90 };
            fs::write(folder.0.join(name.to_string()), "x\n".repeat(length)).unwrap();
        }
        commands(path, &["add ."]).await;
        let saved = sides(From::Commit("HEAD".into()), To::Folder);
        let mut comparison = Comparison::new(path, &saved).await.unwrap();
        let mut sizes = Vec::new();
        for place in 0..10 {
            let body = comparison.body(place, 500, LARGEST_DIFF).await.unwrap();
            sizes.push(body.map(|body| body.hunks[0].0.lines.len()));
        }
        let mut expected = vec![Some(91); 10];
        expected[2] = None;
        assert_eq!(sizes, expected);
    }
}
