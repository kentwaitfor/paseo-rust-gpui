//! Puts the frames of the daemon together.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use paseo_content::diff::{Body, File, Hunk};

use crate::changes::Problem;
use crate::frames::{self, Begin, End, Entry, Frame};

/// The daemon did not keep to the rules, so nothing more of it can be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Broken(Cow<'static, str>);

impl Broken {
    pub(crate) const fn new(why: &'static str) -> Self {
        Self(Cow::Borrowed(why))
    }
}

/// The files of one comparison, revision after revision.
#[derive(Debug, Default)]
pub struct Revisions {
    pending: Option<Pending>,
    committed: Option<Committed>,
}

/// What there is to show after a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    /// The first files are known, but not yet what changed in them.
    Expected(Vec<Arc<File>>),
    /// A file that did not change is still the same one.
    Files {
        files: Vec<Arc<File>>,
        is_too_large: bool,
    },
    Failed(Problem),
}

#[derive(Debug)]
struct Pending {
    revision: u64,
    begin: Begin,
    bodies: HashMap<String, Vec<Hunk>>,
}

#[derive(Debug)]
struct Committed {
    revision: u64,
    files: HashMap<String, Arc<File>>,
}

impl Revisions {
    /// Takes a frame. Most of them show nothing new.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<Option<Told>, Broken> {
        let frames::Told { revision, frame } = frames::read(bytes)?;
        match frame {
            Frame::Begin(begin) => self.begin(revision, begin),
            Frame::Bodies(bodies) => {
                if let Some(pending) = self.pending_in(revision) {
                    pending.add(bodies)?;
                }
                Ok(None)
            }
            Frame::End(end) => match self.pending.take_if(|one| one.revision == revision) {
                Some(pending) => self.end(pending, end).map(Some),
                None => Ok(None),
            },
        }
    }

    fn pending_in(&mut self, revision: u64) -> Option<&mut Pending> {
        self.pending.as_mut().filter(|one| one.revision == revision)
    }

    fn begin(&mut self, revision: u64, begin: Begin) -> Result<Option<Told>, Broken> {
        let known = self.committed.as_ref().map(|committed| committed.revision);
        if begin.base != 0 && Some(begin.base) != known {
            return Err(Broken::new("Unknown diff base revision"));
        }
        let paths: HashSet<_> = begin.entries.iter().map(|entry| &entry.path).collect();
        if paths.len() != begin.entries.len() {
            return Err(Broken::new("Duplicate diff entry"));
        }
        let told = self.committed.is_none().then(|| {
            let files = begin.entries.iter().map(|entry| {
                let body = if entry.is_binary {
                    Body::Binary
                } else {
                    Body::Hunks(vec![])
                };
                Arc::new(entry.file(body))
            });
            Told::Expected(files.collect())
        });
        self.pending = Some(Pending {
            revision,
            begin,
            bodies: HashMap::new(),
        });
        Ok(told)
    }

    fn end(&mut self, mut pending: Pending, end: End) -> Result<Told, Broken> {
        if let Some(problem) = end.problem {
            self.committed = None;
            return Ok(Told::Failed(problem));
        }
        let entries = &pending.begin.entries;
        let known: HashSet<_> = entries.iter().map(|entry| &entry.path).collect();
        if end.omitted.iter().any(|path| !known.contains(path)) {
            return Err(Broken::new("Unknown omitted diff path"));
        }
        let omitted: HashSet<_> = end.omitted.iter().collect();
        let before = self.committed.as_ref().map(|committed| &committed.files);
        let mut files = Vec::with_capacity(entries.len());
        for entry in entries {
            let old = before.and_then(|files| files.get(&entry.path));
            let body = pending.bodies.remove(&entry.path);
            let body = if entry.is_binary {
                Body::Binary
            } else if omitted.contains(&entry.path) {
                Body::TooLarge
            } else if entry.has_body {
                let missing = || Broken(format!("Missing diff body: {}", entry.path).into());
                Body::Hunks(body.ok_or_else(missing)?)
            } else {
                let old = old.filter(|_| pending.begin.base != 0).ok_or_else(|| {
                    Broken(format!("Missing inherited diff: {}", entry.path).into())
                })?;
                old.body.clone()
            };
            files.push(kept(old, entry.file(body)));
        }
        let by_path = files.iter().map(|file| (file.path.clone(), file.clone()));
        self.committed = Some(Committed {
            revision: pending.revision,
            files: by_path.collect(),
        });
        Ok(Told::Files {
            files,
            is_too_large: end.is_too_large,
        })
    }
}

/// The file as it was, if it is the same. Whoever drew it does not have to do so again.
fn kept(old: Option<&Arc<File>>, new: File) -> Arc<File> {
    match old {
        Some(old) if **old == new => old.clone(),
        _ => Arc::new(new),
    }
}

impl Pending {
    fn add(&mut self, bodies: Vec<(String, Vec<Hunk>)>) -> Result<(), Broken> {
        let entries = self.begin.entries.iter();
        let expected: HashSet<_> = entries
            .filter(|entry| entry.has_body)
            .map(|entry| &entry.path)
            .collect();
        for (path, hunks) in bodies {
            if self.bodies.contains_key(&path) {
                return Err(Broken::new("Duplicate diff body"));
            }
            if !expected.contains(&path) {
                return Err(Broken::new("Unexpected diff body"));
            }
            self.bodies.insert(path, hunks);
        }
        Ok(())
    }
}

impl Entry {
    fn file(&self, body: Body) -> File {
        File {
            path: self.path.clone(),
            old_path: self.old_path.clone(),
            change: self.change,
            additions: self.additions,
            deletions: self.deletions,
            body,
        }
    }
}
