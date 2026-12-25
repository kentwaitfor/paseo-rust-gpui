//! The files in their folders. Every order of files comes from here, so that all lists agree.

use std::collections::{BTreeMap, HashSet};

use paseo_content::diff::File;

/// Folders before files, both by name. A folder that only holds one other folder is one with it.
#[derive(Debug, Clone, Default)]
pub struct Tree {
    root: Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Folder {
        /// Of the deepest folder that this row stands for. It stays the same when a new file
        /// divides the row.
        path: String,
        name: String,
        depth: usize,
        /// Of all files below it, also when it is closed.
        additions: u64,
        deletions: u64,
    },
    File {
        /// Its place in the files that the tree was made of.
        index: usize,
        depth: usize,
    },
}

#[derive(Debug, Clone, Default)]
struct Folder {
    folders: BTreeMap<Name, Folder>,
    files: Vec<(Name, usize)>,
    additions: u64,
    deletions: u64,
}

/// Compared by UTF-16 units, as JavaScript does.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Name(Vec<u16>);

impl Name {
    fn new(name: &str) -> Self {
        Self(name.encode_utf16().collect())
    }
}

impl Tree {
    pub fn new<'a>(files: impl IntoIterator<Item = &'a File>) -> Self {
        let mut root = Folder::default();
        for (index, file) in files.into_iter().enumerate() {
            let (folders, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
            let mut folder = &mut root;
            for part in folders.split('/').filter(|part| !part.is_empty()) {
                folder = folder.folders.entry(Name::new(part)).or_default();
                folder.additions += file.additions;
                folder.deletions += file.deletions;
            }
            folder.files.push((Name::new(name), index));
        }
        root.sort();
        Self { root }
    }

    /// Where each file goes in a list without folders, by its place in the files.
    pub fn order(&self) -> Vec<usize> {
        let mut order = vec![];
        self.root.collect(&mut order);
        order
    }

    /// Without what is below the folders in `closed`.
    pub fn rows(&self, closed: &HashSet<String>) -> Vec<Row> {
        let mut rows = vec![];
        self.root.show(&mut rows, "", 0, closed);
        rows
    }

    /// The paths of all folders that have a row.
    pub fn folders(&self) -> Vec<String> {
        let rows = self.rows(&HashSet::new());
        let folders = rows.into_iter().filter_map(|row| match row {
            Row::Folder { path, .. } => Some(path),
            Row::File { .. } => None,
        });
        folders.collect()
    }
}

impl Folder {
    fn sort(&mut self) {
        self.files.sort_by(|one, two| one.0.cmp(&two.0));
        self.folders.values_mut().for_each(Self::sort);
    }

    fn collect(&self, order: &mut Vec<usize>) {
        for folder in self.folders.values() {
            folder.collect(order);
        }
        order.extend(self.files.iter().map(|(_, index)| index));
    }

    fn show(&self, rows: &mut Vec<Row>, above: &str, depth: usize, closed: &HashSet<String>) {
        for (Name(name), folder) in &self.folders {
            let mut folder = folder;
            let mut name = String::from_utf16_lossy(name);
            while folder.files.is_empty()
                && folder.folders.len() == 1
                && let Some((Name(next), only)) = folder.folders.first_key_value()
            {
                name = format!("{name}/{}", String::from_utf16_lossy(next));
                folder = only;
            }
            let path = format!("{above}{name}");
            let below = (!closed.contains(&path)).then(|| format!("{path}/"));
            rows.push(Row::Folder {
                path,
                name,
                depth,
                additions: folder.additions,
                deletions: folder.deletions,
            });
            if let Some(below) = below {
                folder.show(rows, &below, depth + 1, closed);
            }
        }
        let files = self.files.iter();
        rows.extend(files.map(|(_, index)| Row::File {
            index: *index,
            depth,
        }));
    }
}
