//! A change of skills that is finished as a whole or not at all, also if the daemon dies in the
//! middle.
//!
//! What a change can touch is put aside first, together with a record of it. Paseo writes the same
//! records to the same places, so each daemon can clean up after the other.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use paseo_core::skills::{Kind, Selection, Step};
use serde::{Deserialize, Serialize};

use super::copies::{copy, exists, remove};
use super::{Done, MANAGED, SkillError, SkillFolders, failed, managed_text};

const OWNER: &str = "paseo-skills-transaction";
const PREFIX: &str = ".paseo-skills-transaction-";
const RECOVERED: &str = ".paseo-skills-recovered-";
const RECORD: &str = "transaction.json";
const BACKUP: &str = "backup";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    /// Nothing was changed yet.
    Capturing,
    Converging,
}

/// A folder without a readable one of these is not Paseo's and stays.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    owner: String,
    version: u32,
    phase: Phase,
    previous_selection: Selection,
    next_selection: Selection,
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    live_path: PathBuf,
    kind: Kind,
    /// Below the folder of the record, or the whole path of a skill that is being deleted. `None`
    /// if there was nothing.
    #[serde(deserialize_with = "Option::deserialize")]
    backup_path: Option<PathBuf>,
}

/// A change that is being made. It has to be kept or undone.
#[must_use]
#[derive(Debug)]
pub struct Transaction<'a> {
    folders: &'a SkillFolders,
    folder: PathBuf,
    record: Record,
}

impl Transaction<'_> {
    /// Keeps the change, and drops what was put aside.
    pub fn commit(self) -> Done {
        discard(&self.folder, &self.record.entries)
    }

    /// Puts everything back as it was.
    pub fn roll_back(self) -> Done {
        self.folders.restore(&self.folder, &self.record)?;
        discard(&self.folder, &self.record.entries)
    }
}

impl SkillFolders {
    /// Puts aside what these steps can change, and nothing else: whatever somebody else makes in
    /// the meantime must not be lost when this is undone. Skills that are to be deleted are gone
    /// from their folder after this.
    pub fn begin(
        &self,
        previous: &Selection,
        next: &Selection,
        steps: &[Step],
    ) -> Done<Transaction<'_>> {
        let name = format!("{PREFIX}{}", uuid::Uuid::new_v4());
        // Not inside the folder with the skills, where agents would find it.
        let folder = beside(&self.roots.agents).join(&name);
        fs::create_dir_all(&folder).map_err(failed("mkdir", &folder))?;
        let mut begun = Transaction {
            folders: self,
            folder,
            record: Record {
                owner: OWNER.into(),
                version: 1,
                phase: Phase::Capturing,
                previous_selection: previous.clone(),
                next_selection: next.clone(),
                entries: vec![],
            },
        };
        write(&begun.folder, &begun.record)?;
        let captured = self.capture(&name, steps, &mut begun).and_then(|()| {
            begun.record.phase = Phase::Converging;
            write(&begun.folder, &begun.record)
        });
        if let Err(error) = captured {
            discard(&begun.folder, &begun.record.entries)?;
            return Err(error);
        }
        if let Err(error) = put_aside(&begun.record.entries) {
            begun.roll_back()?;
            return Err(error);
        }
        Ok(begun)
    }

    fn capture(&self, name: &str, steps: &[Step], begun: &mut Transaction<'_>) -> Done {
        let mut seen = BTreeSet::new();
        for (place, root) in self.roots.all().into_iter().enumerate() {
            // Two of them can be the same folder.
            if !seen.insert(fs::canonicalize(root).unwrap_or_else(|_| root.to_owned())) {
                continue;
            }
            for step in steps {
                let live_path = root.join(&step.name);
                let backup_path = if !exists(&live_path) {
                    None
                } else if step.kind == Kind::Delete {
                    Some(root.join(name).join(&step.name))
                } else {
                    let backup = Path::new(BACKUP).join(place.to_string()).join(&step.name);
                    let real = match live_path.is_dir() {
                        true => {
                            fs::canonicalize(&live_path).map_err(failed("realpath", &live_path))?
                        }
                        false => live_path.clone(),
                    };
                    copy(&real, &begun.folder.join(&backup))?;
                    Some(backup)
                };
                begun.record.entries.push(Entry {
                    live_path,
                    kind: step.kind,
                    backup_path,
                });
            }
        }
        Ok(())
    }

    /// Cleans up after a daemon that died during a change: the files of the user may be only in
    /// what it had put aside. `chosen` tells whether the change counts.
    pub fn recover(&self, chosen: &Selection) -> Done {
        let mut seen = BTreeSet::new();
        for parent in self.roots.all().map(beside) {
            if !seen.insert(parent) {
                continue;
            }
            for folder in entries_of(parent, PREFIX) {
                let Some(record) = read(&folder) else {
                    continue;
                };
                if !record
                    .entries
                    .iter()
                    .all(|entry| self.is_ours(&folder, entry))
                {
                    continue;
                }
                if *chosen != record.next_selection {
                    if *chosen != record.previous_selection {
                        return Err(SkillError::Unclear(folder));
                    }
                    self.restore(&folder, &record)?;
                }
                discard(&folder, &record.entries)?;
            }
        }
        Ok(())
    }

    /// A record must not make the daemon touch anything but skills of Paseo.
    fn is_ours(&self, folder: &Path, entry: &Entry) -> bool {
        let roots = self.roots.all();
        let mut places = roots.iter().enumerate();
        let place = places.find(|(_, root)| entry.live_path.parent() == Some(root));
        let (Some((place, root)), Some(name)) = (place, entry.live_path.file_name()) else {
            return false;
        };
        if !name
            .to_str()
            .is_some_and(|name| self.names().contains(name))
        {
            return false;
        }
        let Some(backup) = &entry.backup_path else {
            return true;
        };
        let staged = root.join(folder.file_name().unwrap_or_default()).join(name);
        let copied = Path::new(BACKUP).join(place.to_string()).join(name);
        (entry.kind == Kind::Delete && *backup == staged) || *backup == copied
    }

    fn restore(&self, folder: &Path, record: &Record) -> Done {
        if record.phase == Phase::Capturing {
            return Ok(());
        }
        let mut claimed = BTreeSet::new();
        for entry in &record.entries {
            let live = &entry.live_path;
            let backup = entry.backup_path.as_ref().map(|path| folder.join(path));
            if let Some(backup) = backup.as_ref().filter(|backup| !exists(backup)) {
                // Either it was never moved away, or somebody else deleted it.
                if entry.kind == Kind::Delete {
                    continue;
                }
                // An earlier try may have kept it.
                let kept = kept_place(folder, live, backup);
                let near = entries_of(beside(&kept), "").into_iter();
                let mut near = near.filter(|path| is_kept(path, &kept) && !claimed.contains(path));
                let found = near.next();
                claimed.insert(found.ok_or_else(|| SkillError::NoBackup(backup.clone()))?);
                continue;
            }
            match (entry.kind, backup) {
                (Kind::Delete, None) => {}
                (Kind::Delete, Some(backup)) => bring_back(folder, live, &backup)?,
                (_, backup) => self.undo_write(folder, live, backup.as_deref())?,
            }
        }
        Ok(())
    }

    fn undo_write(&self, folder: &Path, live: &Path, backup: Option<&Path>) -> Done {
        let is_there = exists(live);
        if is_there && !live.is_dir() {
            // Somebody else made a file here.
            return backup.map_or(Ok(()), |backup| keep(folder, live, backup));
        }
        let Some(backup) = backup else {
            return match is_there {
                true => self.undo_files(folder, live, None),
                false => Ok(()),
            };
        };
        if fs::symlink_metadata(backup).is_ok_and(|found| found.is_dir()) {
            return self.undo_files(folder, live, Some(backup));
        }
        match is_there {
            true => keep(folder, live, backup),
            false => copy(backup, live),
        }
    }

    /// Undoes what [`SkillFolders::write`] did. Files that are not as it wrote them stay.
    fn undo_files(&self, folder: &Path, live: &Path, backup: Option<&Path>) -> Done {
        let name = live.file_name().unwrap_or_default().to_string_lossy();
        let mut written = self.bundle.get(&*name).cloned().unwrap_or_default();
        written.insert(MANAGED.into(), managed_text(&written).into_bytes());
        for file in all_files(live) {
            let path = live.join(&file);
            let expected = file.to_str().and_then(|file| written.get(file));
            let Some(expected) = expected else { continue };
            if !fs::read(&path).is_ok_and(|now| now == *expected) {
                continue;
            }
            remove(&path)?;
            if let Some(before) = backup.map(|backup| backup.join(&file))
                && exists(&before)
            {
                copy(&before, &path)?;
            }
        }
        if let Some(backup) = backup
            && !merge(live, backup)?
        {
            keep(folder, live, backup)?;
        }
        let is_empty = fs::read_dir(live).is_ok_and(|mut entries| entries.next().is_none());
        if is_empty || !exists(live) {
            remove(live)?;
        }
        Ok(())
    }
}

fn beside(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

/// What is in a folder with such a name, in order. Empty if it cannot be read.
fn entries_of(folder: &Path, prefix: &str) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let named = entries.filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix));
    let mut found: Vec<_> = named.map(|entry| entry.path()).collect();
    found.sort();
    found
}

fn read(folder: &Path) -> Option<Record> {
    let text = fs::read_to_string(folder.join(RECORD)).ok()?;
    let record: Record = serde_json::from_str(&text).ok()?;
    (record.owner == OWNER && record.version == 1).then_some(record)
}

fn write(folder: &Path, record: &Record) -> Done {
    let path = folder.join(RECORD);
    let text = serde_json::to_string_pretty(record).map_err(io::Error::from);
    let written = text.and_then(|text| fs::write(&path, format!("{text}\n")));
    written.map_err(failed("open", &path))
}

/// Skills that are to be deleted are moved within their own folder, so that this is one step also
/// if the folders are on different disks.
fn put_aside(entries: &[Entry]) -> Done {
    for entry in entries.iter().filter(|entry| entry.kind == Kind::Delete) {
        let Some(backup) = &entry.backup_path else {
            continue;
        };
        let folder = beside(backup);
        fs::create_dir_all(folder).map_err(failed("mkdir", folder))?;
        fs::rename(&entry.live_path, backup).map_err(failed("rename", &entry.live_path))?;
    }
    Ok(())
}

fn discard(folder: &Path, entries: &[Entry]) -> Done {
    let backups = entries
        .iter()
        .filter_map(|entry| entry.backup_path.as_ref());
    let staged = backups.filter(|backup| backup.is_absolute());
    for stage in staged.map(|backup| beside(backup)).collect::<BTreeSet<_>>() {
        remove(stage)?;
    }
    remove(folder)
}

/// Brings back a skill that was to be deleted.
fn bring_back(folder: &Path, live: &Path, backup: &Path) -> Done {
    if !exists(live) {
        fs::create_dir_all(beside(live)).map_err(failed("mkdir", beside(live)))?;
        return fs::rename(backup, live).map_err(failed("rename", backup));
    }
    let is_folder = fs::symlink_metadata(backup).is_ok_and(|found| found.is_dir());
    // Somebody else made it again.
    match is_folder && live.is_dir() && merge(live, backup)? {
        true => Ok(()),
        false => keep(folder, live, backup),
    }
}

/// Copies what is missing in `live`. `false` if something there is different, which stays.
fn merge(live: &Path, backup: &Path) -> Done<bool> {
    let into = match live.is_symlink() {
        true => fs::canonicalize(live).map_err(failed("realpath", live))?,
        false => live.to_owned(),
    };
    fs::create_dir_all(&into).map_err(failed("mkdir", &into))?;
    merge_folder(backup, &into)
}

fn merge_folder(from: &Path, into: &Path) -> Done<bool> {
    let mut is_same = true;
    for entry in fs::read_dir(from).map_err(failed("scandir", from))? {
        let source = entry.map_err(failed("scandir", from))?.path();
        let target = into.join(source.file_name().unwrap_or_default());
        let before = fs::symlink_metadata(&source).map_err(failed("lstat", &source))?;
        let Ok(now) = fs::symlink_metadata(&target) else {
            copy(&source, &target)?;
            continue;
        };
        let same_rights = before.permissions().mode() & 0o777 == now.permissions().mode() & 0o777;
        is_same &= if before.is_dir() && now.is_dir() {
            merge_folder(&source, &target)? && same_rights
        } else if before.is_file() && now.is_file() {
            let read = |path: &Path| fs::read(path).map_err(failed("open", path));
            read(&source)? == read(&target)? && same_rights
        } else if before.is_symlink() && now.is_symlink() {
            let leads = |path: &Path| fs::read_link(path).map_err(failed("readlink", path));
            leads(&source)? == leads(&target)?
        } else {
            false
        };
    }
    Ok(is_same)
}

/// Where the old files are kept if they cannot go back to their place. On the same disk as the
/// backup, so that this is one step.
fn kept_place(folder: &Path, live: &Path, backup: &Path) -> PathBuf {
    let id = folder.file_name().unwrap_or_default().to_string_lossy();
    let id = id.strip_prefix(PREFIX).unwrap_or(&id);
    let name = live.file_name().unwrap_or_default().to_string_lossy();
    let near = match backup.starts_with(folder) {
        true => beside(folder),
        false => beside(live),
    };
    near.join(format!("{RECOVERED}{name}-{id}"))
}

/// Whether this is the place, or the place with a number after it.
fn is_kept(path: &Path, place: &Path) -> bool {
    let (path, place) = (path.to_string_lossy(), place.to_string_lossy());
    let rest = path.strip_prefix(&*place);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
}

/// Keeps the old files next to the skills, because somebody else changed the same ones.
fn keep(folder: &Path, live: &Path, backup: &Path) -> Done {
    let place = kept_place(folder, live, backup);
    let numbered = |number: u32| match number {
        0 => place.clone(),
        _ => PathBuf::from(format!("{}-{number}", place.display())),
    };
    let free = (0..).map(numbered).find(|path| !exists(path));
    fs::rename(backup, free.unwrap_or(place)).map_err(failed("rename", backup))
}

/// Every file below a folder. What cannot be read is left out.
fn all_files(folder: &Path) -> Vec<PathBuf> {
    let mut found = vec![];
    let mut left = vec![PathBuf::new()];
    while let Some(below) = left.pop() {
        for entry in fs::read_dir(folder.join(&below))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = below.join(entry.file_name());
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => left.push(name),
                Ok(kind) if kind.is_file() => found.push(name),
                _ => {}
            }
        }
    }
    found
}
