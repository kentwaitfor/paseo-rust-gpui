//! The skills that come with the daemon, and the folders of agent programs that it puts them in.
//!
//! These folders belong to the user, who may have files of their own in them. Only what Paseo put
//! there is changed, and a skill is only removed when the user asked for that.

mod copies;
mod transaction;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use paseo_core::skills::{CodexCopy, Kind, Selection, Shelf, Status, Step, Sums, compare, managed};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::folder::said;
use copies::{exists, kind_of, remove};

/// Which files in the folder of a skill are Paseo's, each with a sum of its content.
const MANAGED: &str = ".paseo-managed-files.json";

const OWN: [(&str, &str); 6] = [
    ("paseo", include_str!("skills/bundle/paseo/SKILL.md")),
    (
        "paseo-advisor",
        include_str!("skills/bundle/paseo-advisor/SKILL.md"),
    ),
    (
        "paseo-committee",
        include_str!("skills/bundle/paseo-committee/SKILL.md"),
    ),
    (
        "paseo-handoff",
        include_str!("skills/bundle/paseo-handoff/SKILL.md"),
    ),
    (
        "paseo-help",
        include_str!("skills/bundle/paseo-help/SKILL.md"),
    ),
    (
        "paseo-plugin",
        include_str!("skills/bundle/paseo-plugin/SKILL.md"),
    ),
];

#[derive(Debug, thiserror::Error)]
pub enum SkillError {
    #[error("{}", said(.error, .call, .path))]
    Disk {
        error: io::Error,
        call: &'static str,
        path: PathBuf,
    },
    #[error("Cannot sync through symbolic link: {}", .0.display())]
    Link(PathBuf),
    #[error("Cannot sync managed path outside skill directory: {0}")]
    Outside(String),
    #[error("Skills transaction backup is missing: {}", .0.display())]
    NoBackup(PathBuf),
    #[error("Cannot safely recover interrupted skills transaction at {}", .0.display())]
    Unclear(PathBuf),
    #[error("Skills changed repeatedly while the selection was being saved")]
    Restless,
}

type Done<T = ()> = Result<T, SkillError>;

fn failed(call: &'static str, path: &Path) -> impl FnOnce(io::Error) -> SkillError {
    let path = path.to_owned();
    move |error| SkillError::Disk { error, call, path }
}

/// The folders that agent programs look for skills in. They are the usual ones, also if a program
/// was told to use others.
#[derive(Debug, Clone)]
struct Roots {
    agents: PathBuf,
    claude: PathBuf,
    /// Codex finds the skills for all agents too, so old copies here are removed.
    codex: PathBuf,
    gemini: PathBuf,
}

impl Roots {
    fn installed(&self) -> [&Path; 3] {
        [&self.agents, &self.claude, &self.gemini]
    }

    /// Paseo's records of unfinished changes name a folder by its place here.
    fn all(&self) -> [&Path; 4] {
        [&self.agents, &self.claude, &self.codex, &self.gemini]
    }
}

/// The files of each skill.
type Bundle = BTreeMap<String, BTreeMap<String, Vec<u8>>>;

/// Does its work on the disk at once, so callers need a thread for that.
#[derive(Debug, Clone)]
pub struct SkillFolders {
    roots: Roots,
    bundle: Arc<Bundle>,
}

impl SkillFolders {
    pub fn new(user_home: &Path) -> Self {
        let skills = OWN.map(|(name, text)| {
            let file = ("SKILL.md".to_owned(), text.as_bytes().to_vec());
            (name.to_owned(), BTreeMap::from([file]))
        });
        Self::with(user_home, Bundle::from(skills))
    }

    fn with(user_home: &Path, bundle: Bundle) -> Self {
        Self {
            roots: Roots {
                agents: user_home.join(".agents/skills"),
                claude: user_home.join(".claude/skills"),
                codex: user_home.join(".codex/skills"),
                gemini: user_home.join(".gemini/config/skills"),
            },
            bundle: Arc::new(bundle),
        }
    }

    fn names(&self) -> BTreeSet<String> {
        managed(self.bundle.keys().cloned())
    }

    /// What is in the folders now, compared with what the user wants.
    pub fn status(&self, selection: &Selection) -> Done<Status> {
        let names = self.names();
        let shelves = self.roots.installed().map(|root| shelf(root, &names));
        let shelves = shelves.into_iter().collect::<Done<Vec<_>>>()?;
        let mut codex = BTreeMap::new();
        for name in shelf(&self.roots.codex, &names)?.into_keys() {
            let copy = if self.is_alias(&name) {
                CodexCopy::Alias
            } else if managed_files(&self.roots.codex.join(&name)).is_some() {
                CodexCopy::Managed
            } else {
                CodexCopy::Unmanaged
            };
            codex.insert(name, copy);
        }
        let bundle = self.bundle.iter().map(|(name, files)| {
            let files = files.iter();
            let sums = files.map(|(file, content)| (file.clone(), sum(content)));
            (name.clone(), sums.collect())
        });
        let bundle: Shelf = bundle.collect();
        Ok(compare(&bundle, &shelves, &codex, selection))
    }

    /// Whether the folder that Codex reads is one of the installed ones by another path.
    fn is_alias(&self, name: &str) -> bool {
        let real = |root: &Path| fs::canonicalize(root.join(name)).ok();
        let codex = real(&self.roots.codex);
        codex.is_some()
            && self
                .roots
                .installed()
                .iter()
                .any(|root| real(root) == codex)
    }

    /// Adds and updates skills. It goes on after a failure, so that a folder that cannot be
    /// written to does not keep the others from getting their files, and then tells the first.
    pub fn write(&self, steps: &[Step]) -> Done {
        let mut first = Ok(());
        for step in steps.iter().filter(|step| step.kind != Kind::Delete) {
            let Some(files) = self.bundle.get(&step.name) else {
                continue;
            };
            let mut written = Ok(());
            for root in self.roots.installed() {
                written = written.and(write_skill(files, &root.join(&step.name)));
            }
            if written.is_ok() && !self.is_alias(&step.name) {
                written = retire(&self.roots.codex.join(&step.name));
            }
            first = first.and(written);
        }
        first
    }

    /// Removes every skill of Paseo from every folder, and tells the first failure at the end.
    pub fn remove_all(&self) -> Done {
        let mut first = Ok(());
        for name in self.names() {
            for root in self.roots.all() {
                let removed = remove(&root.join(&name));
                first = first.and(match removed {
                    // Nothing can be below a file.
                    Err(SkillError::Disk { error, .. })
                        if error.kind() == io::ErrorKind::NotADirectory =>
                    {
                        Ok(())
                    }
                    removed => removed,
                });
            }
        }
        first
    }
}

fn sum(content: &[u8]) -> String {
    let sum = Sha256::digest(content);
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The sum of a file, or `None` if it cannot be read.
fn sum_of(path: &Path) -> Option<String> {
    Some(sum(&fs::read(path).ok()?))
}

fn shelf(root: &Path, names: &BTreeSet<String>) -> Done<Shelf> {
    let mut found = Shelf::new();
    for name in names {
        let folder = root.join(name);
        if !folder.is_dir() {
            continue;
        }
        let mut sums = Sums::new();
        for file in files_below(&folder)? {
            let path = folder.join(&file);
            let content = fs::read(&path).map_err(failed("open", &path))?;
            sums.insert(file, sum(&content));
        }
        found.insert(name.clone(), sums);
    }
    Ok(found)
}

/// Every file in the folder of a skill, without links and without Paseo's own list.
fn files_below(folder: &Path) -> Done<Vec<String>> {
    let mut found = vec![];
    let mut left = vec![PathBuf::new()];
    while let Some(below) = left.pop() {
        let path = folder.join(&below);
        for entry in fs::read_dir(&path).map_err(failed("scandir", &path))? {
            let entry = entry.map_err(failed("scandir", &path))?;
            let kind = entry.file_type().map_err(failed("lstat", &entry.path()))?;
            let name = below.join(entry.file_name());
            if kind.is_dir() {
                left.push(name);
            } else if kind.is_file() && name != Path::new(MANAGED) {
                found.push(name.to_string_lossy().into_owned());
            }
        }
    }
    Ok(found)
}

/// The files that Paseo put into the folder of a skill. `None` if it did not write that down.
fn managed_files(folder: &Path) -> Option<Map<String, Value>> {
    let text = fs::read_to_string(folder.join(MANAGED)).ok()?;
    let mut list: Value = serde_json::from_str(&text).ok()?;
    if list["version"] != 1 {
        return None;
    }
    match list["files"].take() {
        Value::Object(files) => Some(files),
        _ => None,
    }
}

/// The list as Paseo writes it.
fn managed_text(files: &BTreeMap<String, Vec<u8>>) -> String {
    let files = files.iter();
    let files: Map<_, _> = files
        .map(|(file, content)| (file.clone(), sum(content).into()))
        .collect();
    format!("{:#}\n", json!({ "version": 1, "files": files }))
}

/// Where a file of a skill is. Nothing may lead out of the folder of the skill, neither the name
/// nor a link on the way.
fn inside(folder: &Path, file: &str) -> Done<PathBuf> {
    let outside = || SkillError::Outside(file.to_owned());
    let mut way: Vec<&std::ffi::OsStr> = vec![];
    for part in Path::new(file).components() {
        match part {
            Component::Normal(part) => way.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                way.pop().ok_or_else(outside)?;
            }
            Component::RootDir | Component::Prefix(_) => return Err(outside()),
        }
    }
    let mut path = folder.to_owned();
    for part in way {
        path.push(part);
        match kind_of(&path)? {
            Some(kind) if kind.is_symlink() => return Err(SkillError::Link(path)),
            Some(_) => {}
            None => break,
        }
    }
    Ok(folder.join(file))
}

fn write_skill(files: &BTreeMap<String, Vec<u8>>, folder: &Path) -> Done {
    let list = inside(folder, MANAGED)?;
    let before = managed_files(folder).unwrap_or_default();
    for file in files.keys().chain(before.keys()) {
        inside(folder, file)?;
    }
    for (file, content) in files {
        write_if_new(&folder.join(file), content)?;
    }
    let mut gone = before;
    gone.retain(|file, _| !files.contains_key(file));
    remove_unchanged(folder, &gone)?;
    write_if_new(&list, managed_text(files).as_bytes())
}

fn write_if_new(path: &Path, content: &[u8]) -> Done {
    if fs::read(path).is_ok_and(|there| there == content) {
        return Ok(());
    }
    let folder = path.parent().unwrap_or(path);
    fs::create_dir_all(folder).map_err(failed("mkdir", folder))?;
    fs::write(path, content).map_err(failed("open", path))
}

/// Removes files that are still as Paseo wrote them, and the folders that are empty then.
fn remove_unchanged(folder: &Path, files: &Map<String, Value>) -> Done {
    let mut emptied = BTreeSet::new();
    for (file, before) in files {
        let path = folder.join(file);
        if sum_of(&path).is_none_or(|now| *before != *now) {
            continue;
        }
        remove(&path)?;
        let parents = Path::new(file).ancestors().skip(1);
        emptied.extend(parents.filter(|parent| !parent.as_os_str().is_empty()));
    }
    // A folder comes after those that it is in.
    for parent in emptied.iter().rev() {
        let _ = fs::remove_dir(folder.join(parent));
    }
    Ok(())
}

/// Takes Paseo's files out of the folder of a skill that is not used any more. What the user
/// changed or added stays.
fn retire(folder: &Path) -> Done {
    if !fs::symlink_metadata(folder).is_ok_and(|kind| kind.is_dir()) {
        return Ok(());
    }
    let Some(files) = managed_files(folder) else {
        return Ok(());
    };
    let list = inside(folder, MANAGED)?;
    for file in files.keys() {
        inside(folder, file)?;
    }
    remove_unchanged(folder, &files)?;
    remove(&list)?;
    match fs::remove_dir(folder) {
        Err(error) if exists(folder) && error.kind() != io::ErrorKind::DirectoryNotEmpty => {
            Err(failed("rmdir", folder)(error))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
