//! A text while somebody writes in it: what is saved of it, and what happens if the file changes meanwhile.
//!
//! Nothing that was typed gets lost quietly. It is on the disk, or on its way there, or still here, with a reason that
//! the person can see.

use std::mem;
use std::sync::Arc;
use std::time::Duration;

/// How long nothing is typed before it is saved.
pub const PAUSE: Duration = Duration::from_millis(800);

const MARK: &str = "\u{feff}";

/// What the disk had at one time. The daemon writes only over the version that it is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub modified_at: String,
    pub revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    pub bytes: Arc<[u8]>,
    pub version: Version,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRead {
    Missing,
    /// What went wrong, in words for a person.
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotWritten {
    /// The disk has another version.
    Changed,
    Deleted,
    Failed(String),
}

/// What the daemon says about the file while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Changed(Version),
    /// Somebody else wrote it, and whoever tells this does not know which version it is now.
    Rewritten,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflict {
    Changed,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Loading,
    /// It could not be read. Nothing can be typed yet.
    Unread(String),
    Clean,
    Dirty,
    Saving,
    /// The person has to choose. Nothing is saved until then.
    Conflict(Conflict),
    Unsaved(String),
}

/// Which file may be replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Over {
    Version(Version),
    /// The person said so.
    Anything,
}

/// Only the answer to the last question counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading(u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    /// The whole file.
    pub text: Arc<str>,
    pub over: Over,
}

/// What has to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    /// Answer with [`Draft::read`].
    Read(Reading),
    /// Answer with [`Draft::written`]. There is only one at a time.
    Write(Write),
    /// Call [`Draft::save`] after a [`PAUSE`]. It starts anew each time.
    Wait,
    StopWaiting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    /// The person wants what is on the disk, and gives up what was typed until then.
    Reload { edits: u64 },
    /// The disk may have something else.
    Compare,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Saving {
    /// It may go as soon as nobody holds it.
    Held(Over),
    Sent {
        text: Arc<str>,
        /// What was typed since then is to be saved too.
        goes_on: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Later {
    Hear(News),
    Compare,
}

#[derive(Debug)]
pub struct Draft {
    text: Arc<str>,
    /// How its lines end.
    line_break: &'static str,
    /// The file starts with a byte order mark.
    has_mark: bool,
    /// What this read or wrote last.
    persisted: Arc<str>,
    version: Option<Version>,
    status: Status,
    is_modified: bool,
    edits: u64,
    reading: Option<(Reading, Reason)>,
    readings: u64,
    saving: Option<Saving>,
    is_held: bool,
    /// What has to be looked into once it is saved.
    later: Option<Later>,
    wishes: Vec<Wish>,
}

impl Draft {
    /// Starts to read the file.
    pub fn open() -> Self {
        let nothing: Arc<str> = "".into();
        let mut draft = Self {
            text: nothing.clone(),
            line_break: "\n",
            has_mark: false,
            persisted: nothing,
            version: None,
            status: Status::Loading,
            is_modified: false,
            edits: 0,
            reading: None,
            readings: 0,
            saving: None,
            is_held: false,
            later: None,
            wishes: Vec::new(),
        };
        draft.reload();
        draft
    }

    /// As it would be in the file, without the byte order mark.
    pub fn text(&self) -> &Arc<str> {
        &self.text
    }

    /// Its lines, which all end with a line feed.
    pub fn lines(&self) -> String {
        self.text.replace("\r\n", "\n").replace('\r', "\n")
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// It is not what the file said when this read or wrote it last.
    pub fn is_modified(&self) -> bool {
        self.is_modified
    }

    pub fn is_open(&self) -> bool {
        !matches!(self.status, Status::Loading | Status::Unread(_))
    }

    pub fn take_wishes(&mut self) -> Vec<Wish> {
        mem::take(&mut self.wishes)
    }

    /// The lines are now these, which end with a line feed.
    pub fn edit(&mut self, lines: &str) {
        if !self.is_open() {
            return;
        }
        let text: Arc<str> = match self.line_break {
            "\n" => lines.into(),
            other => lines.replace('\n', other).into(),
        };
        if text == self.text {
            return;
        }
        self.edits += 1;
        // While something else is on its way, nobody knows what the file says.
        self.is_modified = text != self.persisted || self.saving.is_some();
        self.text = text;
        if matches!(self.status, Status::Conflict(_)) {
            return;
        }
        if self.is_modified {
            self.status = Status::Dirty;
            self.wishes.push(Wish::Wait);
        } else {
            self.status = Status::Clean;
            self.wishes.push(Wish::StopWaiting);
        }
    }

    /// Saves what is not saved yet.
    pub fn save(&mut self) {
        if matches!(self.status, Status::Dirty | Status::Unsaved(_)) {
            self.write(false);
        }
    }

    /// Writes over a file that was changed by somebody else.
    pub fn overwrite(&mut self) {
        if self.status == Status::Conflict(Conflict::Changed) {
            self.write(true);
        }
    }

    /// Takes what is on the disk instead.
    pub fn reload(&mut self) {
        let edits = self.edits;
        self.ask(Reason::Reload { edits });
    }

    /// Nothing is sent while the person is asked whether to give it up.
    pub fn hold(&mut self) {
        self.is_held = true;
    }

    pub fn let_go(&mut self) {
        self.is_held = false;
        if let Some(Saving::Held(over)) = &self.saving {
            let over = over.clone();
            self.send(over);
        }
    }

    /// What still has to be written if this ends now. If something is on its way, it has to wait for that, and to be
    /// written over the version that comes of it.
    pub fn rest(&self) -> Option<Write> {
        if !self.is_modified || matches!(self.status, Status::Conflict(_)) {
            return None;
        }
        if let Some(Saving::Sent { text, .. }) = &self.saving
            && *text == self.text
        {
            return None;
        }
        Some(Write {
            text: self.file_text(),
            over: match &self.saving {
                Some(Saving::Held(over)) => over.clone(),
                _ => Over::Version(self.version.clone()?),
            },
        })
    }

    pub fn hear(&mut self, news: News) {
        if !self.is_open() {
            // It may be there by now.
            if news != News::Deleted {
                self.reload();
            }
            return;
        }
        if self.saving.is_some() {
            self.later = Some(Later::Hear(news));
            return;
        }
        let is_deleted = self.status == Status::Conflict(Conflict::Deleted);
        match news {
            // What this wrote itself, for one.
            News::Changed(version) if self.version.as_ref() == Some(&version) && !is_deleted => {}
            News::Deleted if is_deleted => {}
            // Programs may delete a file for a moment while they write it, so this always looks again.
            News::Changed(_) | News::Rewritten | News::Deleted => self.ask(Reason::Compare),
        }
    }

    pub fn read(&mut self, reading: Reading, answer: Result<Contents, NotRead>) {
        let Some((_, reason)) = self.reading.take_if(|(own, _)| *own == reading) else {
            return;
        };
        let contents = match answer {
            Ok(contents) => contents,
            Err(problem) if !self.is_open() => {
                self.status = Status::Unread(match problem {
                    NotRead::Missing => "File not found".into(),
                    NotRead::Failed(problem) => problem,
                });
                return;
            }
            Err(NotRead::Missing) if reason == Reason::Compare => {
                self.conflict(Conflict::Deleted);
                return;
            }
            // It stays as it is.
            Err(_) => return,
        };
        let whole = String::from_utf8_lossy(&contents.bytes);
        let text = whole.strip_prefix(MARK);
        let has_mark = text.is_some();
        let text = text.unwrap_or(&whole);
        let is_wanted = reason == Reason::Reload { edits: self.edits };
        if is_wanted || !self.is_modified && *text != *self.persisted {
            self.text = text.into();
            self.persisted = self.text.clone();
            self.line_break = line_break(text);
            self.is_modified = false;
            self.status = Status::Clean;
            self.wishes.push(Wish::StopWaiting);
        } else if *text != *self.persisted {
            self.conflict(Conflict::Changed);
            return;
        } else if matches!(self.status, Status::Conflict(_)) {
            self.settle();
        }
        self.has_mark = has_mark;
        self.version = Some(contents.version);
    }

    pub fn written(&mut self, answer: Result<Version, NotWritten>) {
        let Some(Saving::Sent { text, goes_on }) = self.saving.take() else {
            return;
        };
        match answer {
            Ok(version) => {
                self.persisted = text;
                self.version = Some(version);
                self.is_modified = self.text != self.persisted;
                if goes_on && self.is_modified {
                    self.write(false);
                    return;
                }
                let is_waiting = self.status == Status::Dirty;
                self.status = Status::Clean;
                if self.is_modified {
                    self.status = Status::Dirty;
                    // The pause since the last letter goes on.
                    if !is_waiting {
                        self.wishes.push(Wish::Wait);
                    }
                }
            }
            Err(problem @ (NotWritten::Changed | NotWritten::Deleted)) => {
                self.is_modified = self.text != self.persisted;
                self.conflict(match problem {
                    NotWritten::Deleted => Conflict::Deleted,
                    _ => Conflict::Changed,
                });
            }
            Err(NotWritten::Failed(_)) if goes_on => {
                self.write(false);
                return;
            }
            Err(NotWritten::Failed(problem)) => {
                if self.status != Status::Dirty {
                    self.status = Status::Unsaved(problem);
                }
            }
        }
        match self.later.take() {
            Some(Later::Hear(news)) => self.hear(news),
            Some(Later::Compare) => self.ask(Reason::Compare),
            None => {}
        }
    }

    fn ask(&mut self, reason: Reason) {
        self.readings += 1;
        let reading = Reading(self.readings);
        self.reading = Some((reading, reason));
        self.wishes.push(Wish::Read(reading));
    }

    fn write(&mut self, is_forced: bool) {
        let over = match &self.version {
            _ if is_forced => Over::Anything,
            Some(version) => Over::Version(version.clone()),
            None => return,
        };
        self.wishes.push(Wish::StopWaiting);
        self.status = Status::Saving;
        // The answer could be what was there before.
        if self.reading.take().is_some() {
            self.later = Some(Later::Compare);
        }
        match &mut self.saving {
            Some(Saving::Sent { goes_on, .. }) => *goes_on = true,
            Some(Saving::Held(_)) => {}
            None if self.is_held => self.saving = Some(Saving::Held(over)),
            None => self.send(over),
        }
    }

    fn send(&mut self, over: Over) {
        self.saving = Some(Saving::Sent {
            text: self.text.clone(),
            goes_on: false,
        });
        let text = self.file_text();
        self.wishes.push(Wish::Write(Write { text, over }));
    }

    fn file_text(&self) -> Arc<str> {
        if self.has_mark {
            format!("{MARK}{}", self.text).into()
        } else {
            self.text.clone()
        }
    }

    fn conflict(&mut self, conflict: Conflict) {
        self.status = Status::Conflict(conflict);
        self.wishes.push(Wish::StopWaiting);
    }

    /// There is no conflict any more.
    fn settle(&mut self) {
        if self.is_modified {
            self.status = Status::Dirty;
            self.wishes.push(Wish::Wait);
        } else {
            self.status = Status::Clean;
        }
    }
}

/// How the first line ends.
fn line_break(text: &str) -> &'static str {
    match text.find(['\n', '\r']) {
        Some(at) if text[at..].starts_with("\r\n") => "\r\n",
        Some(at) if text[at..].starts_with('\r') => "\r",
        _ => "\n",
    }
}
