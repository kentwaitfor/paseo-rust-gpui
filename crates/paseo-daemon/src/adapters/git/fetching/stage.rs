//! A folder for what Git downloads, until all of it is there.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::io::{self, ErrorKind};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rand::RngExt;
use rand::distr::Alphanumeric;
use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process};
use sha2::{Digest, Sha256};

/// The names are Paseo's, so each can clean up after the other. `git gc` also knows the start.
const START: &str = "tmp_objdir-paseo-fetch-";
/// A folder without a living owner stays for this long, because another process can have got the
/// owner's number.
const PATIENCE: Duration = Duration::from_secs(60);

/// Tells this machine from others that use the same disk, where process numbers mean other programs.
static PLACE: LazyLock<String> = LazyLock::new(|| {
    let mut place = rustix::system::uname().nodename().to_bytes().to_vec();
    if let Ok(numbers) = fs::read_link("/proc/self/ns/pid") {
        place.extend(numbers.into_os_string().into_encoded_bytes());
    }
    let hash = Sha256::digest(&place);
    hash[..4].iter().map(|byte| format!("{byte:02x}")).collect()
});
/// Tells this run of the daemon from another one with the same process number.
static RUN: LazyLock<String> = LazyLock::new(|| format!("{:08x}", rand::random::<u32>()));
/// The folders that this daemon uses now.
static IN_USE: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// Is deleted when this is dropped.
pub struct Stage {
    folder: PathBuf,
    /// Where the repository has its commits and files.
    objects: PathBuf,
}

impl Stage {
    /// Also deletes what fetches left behind that never ended.
    pub fn new(objects: PathBuf) -> io::Result<Self> {
        // Until the new folder is noted, nobody may look for abandoned ones.
        let mut in_use = in_use();
        let in_use = in_use.get_or_insert_default();
        sweep(&objects, in_use);
        let start = format!("{START}{}-{}-{}-", *PLACE, std::process::id(), *RUN);
        let folder = loop {
            let mut any = rand::rng();
            let end: String = (0..6).map(|_| any.sample(Alphanumeric) as char).collect();
            let folder = objects.join(format!("{start}{end}"));
            match DirBuilder::new().mode(0o700).create(&folder) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                made => break made.map(|()| folder)?,
            }
        };
        in_use.insert(folder.clone());
        Ok(Self { folder, objects })
    }

    /// Has Git write here, and still find what the repository has.
    pub fn variables(&self) -> [(&'static str, OsString); 2] {
        const OTHERS: &str = "GIT_ALTERNATE_OBJECT_DIRECTORIES";
        // Without the quotes, a colon in the path would divide it.
        let path = self.objects.to_string_lossy();
        let path = path.replace('\\', "\\\\").replace('"', "\\\"");
        let mut others = OsString::from(format!("\"{path}\""));
        if let Some(before) = std::env::var_os(OTHERS).filter(|before| !before.is_empty()) {
            others.push(":");
            others.push(before);
        }
        [
            ("GIT_OBJECT_DIRECTORY", self.folder.clone().into()),
            (OTHERS, others),
        ]
    }

    /// Moves everything to the repository.
    pub fn deliver(&self) -> io::Result<()> {
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            let name = entry.file_name();
            let is_hex = |byte: &u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
            let bytes = name.as_encoded_bytes();
            if bytes.len() != 2 || !bytes.iter().all(is_hex) || !entry.file_type()?.is_dir() {
                continue;
            }
            let to = self.objects.join(&name);
            fs::create_dir_all(&to)?;
            for file in fs::read_dir(entry.path())? {
                let file = file?;
                deliver(&file.path(), &to.join(file.file_name()))?;
            }
        }
        let packs = match fs::read_dir(self.folder.join("pack")) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            packs => packs?,
        };
        let mut packs: Vec<PathBuf> = packs
            .map(|pack| pack.map(|pack| pack.path()))
            .collect::<io::Result<_>>()?;
        packs.retain(|pack| {
            let name = pack.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("pack-") && !name.ends_with(".keep")
        });
        // Git finds a pack through its index, so that comes last.
        packs.sort_by_key(|pack| pack.extension().is_some_and(|end| end == "idx"));
        if packs.is_empty() {
            return Ok(());
        }
        let to = self.objects.join("pack");
        fs::create_dir_all(&to)?;
        for pack in packs {
            deliver(&pack, &to.join(pack.file_name().unwrap_or_default()))?;
        }
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.folder) {
            tracing::debug!(folder = %self.folder.display(), %error, "a download is still there");
        }
        in_use().get_or_insert_default().remove(&self.folder);
    }
}

fn in_use() -> MutexGuard<'static, Option<HashSet<PathBuf>>> {
    // Every change is a single step, so the set is whole after a panic.
    IN_USE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The name of a file says what is in it, so one that is already there is the same.
fn deliver(from: &Path, to: &Path) -> io::Result<()> {
    match fs::hard_link(from, to) {
        Ok(()) => {
            let _ = fs::remove_file(from);
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(_) => fs::rename(from, to),
    }
}

/// Deletes the folders of fetches that never ended.
fn sweep(objects: &Path, in_use: &HashSet<PathBuf>) {
    let Ok(entries) = fs::read_dir(objects) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(owner) = name.to_str().and_then(Owner::read) else {
            continue;
        };
        let path = entry.path();
        if owner.place == *PLACE && owner.is_gone(&path, in_use) {
            let _ = fs::remove_dir_all(path);
        }
    }
}

/// Who made a folder, as its name says.
#[derive(Debug, PartialEq, Eq)]
struct Owner<'a> {
    place: &'a str,
    process: &'a str,
    run: &'a str,
}

impl<'a> Owner<'a> {
    fn read(name: &'a str) -> Option<Self> {
        let mut parts = name.strip_prefix(START)?.split('-');
        let (place, process) = (parts.next()?, parts.next()?);
        let (run, end) = (parts.next()?, parts.next()?);
        let is_hash = |part: &str| {
            let is_hex = |byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
            part.len() == 8 && part.bytes().all(is_hex)
        };
        let is_ours = is_hash(place)
            && !process.is_empty()
            && process.bytes().all(|byte| byte.is_ascii_digit())
            && is_hash(run)
            && end.len() == 6
            && end.bytes().all(|byte| byte.is_ascii_alphanumeric())
            && parts.next().is_none();
        is_ours.then_some(Self {
            place,
            process,
            run,
        })
    }

    fn is_gone(&self, folder: &Path, in_use: &HashSet<PathBuf>) -> bool {
        if self.run == *RUN {
            return !in_use.contains(folder);
        }
        if self.process == std::process::id().to_string() {
            return true;
        }
        // A number that no process can have says nothing.
        let process = self.process.parse().ok().and_then(Pid::from_raw);
        let is_dead = process.is_some_and(|id| test_kill_process(id) == Err(Errno::SRCH));
        let changed = fs::metadata(folder).and_then(|about| about.modified());
        let age = changed.ok().and_then(|at| at.elapsed().ok());
        is_dead && age.is_some_and(|age| age > PATIENCE)
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;
    use crate::adapters::files::TestFolder;

    /// More than any system gives to a process.
    const NOBODY: &str = "2147483646";

    #[test]
    fn only_abandoned_folders_are_deleted() {
        let base = TestFolder::new();
        let (place, run) = (&*PLACE, &*RUN);
        let me = std::process::id();
        let used = Stage::new(base.0.clone()).unwrap();
        let old = SystemTime::now() - 2 * PATIENCE;
        let make = |name: String, is_old: bool| {
            let folder = base.0.join(name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("part"), "").unwrap();
            if is_old {
                fs::File::open(&folder).unwrap().set_modified(old).unwrap();
            }
            folder
        };
        let gone = [
            make(format!("{START}{place}-{me}-{run}-abcdef"), false),
            make(format!("{START}{place}-{me}-00000000-abcdef"), false),
            make(format!("{START}{place}-{NOBODY}-00000000-abcdef"), true),
        ];
        let stay = [
            used.folder.clone(),
            make(format!("{START}{place}-{NOBODY}-00000000-abcdeg"), false),
            make(format!("{START}{place}-1-00000000-abcdef"), true),
            make(format!("{START}00000000-{NOBODY}-00000000-abcdef"), true),
            make(format!("{START}{place}-{NOBODY}-00000000-abcdef-x"), true),
            make("tmp_objdir-incoming-abcdef".into(), true),
        ];
        let second = Stage::new(base.0.clone()).unwrap();
        assert!(gone.iter().all(|folder| !folder.exists()));
        assert!(stay.iter().all(|folder| folder.exists()));
        let folder = second.folder.clone();
        assert!(folder.exists());
        drop(second);
        assert!(!folder.exists());
    }

    #[test]
    fn everything_but_marks_is_delivered() {
        let base = TestFolder::new();
        let stage = Stage::new(base.0.clone()).unwrap();
        for folder in ["ab", "pack", "info"] {
            fs::create_dir(stage.folder.join(folder)).unwrap();
        }
        fs::create_dir(base.0.join("ab")).unwrap();
        fs::write(base.0.join("ab/old"), "same").unwrap();
        for name in ["ab/old", "ab/new", "pack/pack-1.idx", "pack/pack-1.pack"] {
            fs::write(stage.folder.join(name), "same").unwrap();
        }
        for name in ["pack/pack-1.keep", "pack/tmp_pack_x", "info/x"] {
            fs::write(stage.folder.join(name), "").unwrap();
        }
        stage.deliver().unwrap();
        for name in ["ab/old", "ab/new", "pack/pack-1.idx", "pack/pack-1.pack"] {
            assert_eq!(fs::read_to_string(base.0.join(name)).unwrap(), "same");
        }
        for name in ["pack/pack-1.keep", "pack/tmp_pack_x", "info"] {
            assert!(!base.0.join(name).exists(), "{name}");
        }
    }
}
