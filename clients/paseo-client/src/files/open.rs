//! Files that somebody looks at and writes to.
//!
//! An open file remembers the version that it last read or wrote, and writes only over that one.
//! It tells of each other version on the disk once.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use paseo_protocol::{
    FileSubscribeRequest, FileVersion, FileVersionReady, FileVersionReadyKind, FileWriteRequest,
    FileWriteRequestContentEncoding, FileWriteResult, SessionOutboundMessage,
};

use super::{AboutFile, FileKind, FileRead, Read, ReadFile, refused};
use crate::connection::{Connection, Effect, QuestionId, State, SubscriptionId};
use crate::hello::ServerInfo;
use crate::prompts::base64;
use crate::questions::Failure;
use crate::time::Moment;

const BYTE_ORDER_MARK: &[u8] = "\u{feff}".as_bytes();

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FileId(u64);

impl FileId {
    /// One that no other file has.
    pub fn unique() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// What there is to see of a file. Once it was there, this does not go back to
/// [`Shown::Missing`], so that a view can keep what it shows. [`News::Deleted`] tells it.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Shown {
    #[default]
    Loading,
    Ready(AboutFile),
    Missing,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum News {
    Shown(Shown),
    /// Somebody else wrote it.
    Changed,
    /// It is gone, and trying to read it showed that too.
    Deleted,
}

/// Why a file was not read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Trouble {
    #[error("The file changed on disk.")]
    Changed,
    #[error("The file was deleted.")]
    Deleted,
    #[error("The file tab was closed.")]
    Closed,
    #[error(transparent)]
    Failed(#[from] Failure),
}

pub type Done<T> = Box<dyn FnOnce(Result<T, Trouble>) + Send>;

/// All files that are open.
#[derive(Default)]
pub struct OpenFiles {
    /// The daemon of the last connection.
    server: Option<ServerInfo>,
    files: BTreeMap<FileId, OpenFile>,
    looks: BTreeMap<SubscriptionId, Look>,
    questions: BTreeMap<QuestionId, For>,
    /// How often somebody began to look at a file.
    looked: u64,
}

/// What a question is for.
enum For {
    /// Older daemons only say what kind of file it is when it is read.
    Kind(SubscriptionId, Box<FileVersionReady>),
    /// Still older ones do not tell when it changes.
    About(FileId, LookId),
    Deletion(FileId),
    Text(FileId, Done<String>),
    Bytes(FileId, Done<FileRead>),
    Write(FileId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LookId(u64);

/// A subscription to a file. It can outlast the wish for it, because it only ends once it began.
struct Look {
    file: FileId,
    id: LookId,
    /// The question for the whole file.
    whole: ReadFile,
    kind: Option<(FileKind, String)>,
    has_begun: bool,
}

struct OpenFile {
    workspace: String,
    path: String,
    /// `None` once it is closed.
    tell: Option<Box<dyn FnMut(News) + Send>>,
    looking: Option<Looking>,
    shown: Shown,
    about: Option<AboutFile>,
    /// What the daemon said last.
    latest: Option<Shown>,
    /// What was read or written last.
    base: Option<Version>,
    /// The versions that were read, written or told of.
    seen: BTreeSet<String>,
    is_deleted: bool,
    confirms_deletion: bool,
    has_mark: bool,
    jobs: VecDeque<Job>,
    writing: Option<Writing>,
    holds: usize,
}

struct Looking {
    id: LookId,
    /// `None` until it began.
    subscription: Option<SubscriptionId>,
    waits_for_daemon: bool,
}

/// These go one after the other, but reads do not wait for each other.
enum Job {
    Text(Done<String>),
    Bytes(Done<FileRead>),
    Write(Write),
}

struct Write {
    content: Content,
    force: bool,
    done: Done<Version>,
}

#[derive(Clone)]
enum Content {
    Text(String),
    Bytes(Arc<[u8]>),
}

struct Writing {
    write: Write,
    was_sent: bool,
    is_second_try: bool,
}

/// What the disk had at one time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub size: u64,
    /// As the daemon wrote it.
    pub modified_at: String,
    /// Older daemons do not tell it.
    pub revision: Option<String>,
}

impl Version {
    fn key(&self) -> String {
        let old = || format!("{}:{}", self.size, self.modified_at);
        self.revision.clone().unwrap_or_else(old)
    }
}

impl From<&AboutFile> for Version {
    fn from(about: &AboutFile) -> Self {
        Self {
            size: about.size,
            modified_at: about.modified_at.clone(),
            revision: about.revision.clone(),
        }
    }
}

impl From<&FileVersionReady> for Version {
    fn from(version: &FileVersionReady) -> Self {
        Self {
            size: whole(version.size),
            modified_at: version.modified_at.clone(),
            revision: version.revision.clone(),
        }
    }
}

fn whole(size: i64) -> u64 {
    size.try_into().unwrap_or_default()
}

impl OpenFiles {
    /// Opens a file under this name, but does not look at it yet. `tell` is called with all that
    /// happens to it.
    pub fn open(
        &mut self,
        id: FileId,
        workspace: &str,
        path: &str,
        tell: impl FnMut(News) + Send + 'static,
    ) {
        let file = OpenFile {
            workspace: workspace.to_owned(),
            path: path.to_owned(),
            tell: Some(Box::new(tell)),
            looking: None,
            shown: Shown::Loading,
            about: None,
            latest: None,
            base: None,
            seen: BTreeSet::new(),
            is_deleted: false,
            confirms_deletion: false,
            has_mark: false,
            jobs: VecDeque::new(),
            writing: None,
            holds: 0,
        };
        self.files.insert(id, file);
    }

    /// Nothing more is told of it. A write that the daemon has already still counts, and all others
    /// are dropped.
    pub fn close(&mut self, now: Moment, connection: &mut Connection, id: FileId) {
        self.stop_looking(now, connection, id);
        let Some(file) = self.files.get_mut(&id) else {
            return;
        };
        file.tell = None;
        if file.writing.as_ref().is_some_and(|write| !write.was_sent)
            && let Some(writing) = file.writing.take()
        {
            (writing.write.done)(Err(Trouble::Closed));
        }
        self.go_on(now, connection, id);
    }

    /// Whether somebody can see the file. Whoever comes back is told what changed meanwhile.
    pub fn look(&mut self, now: Moment, connection: &mut Connection, id: FileId, looks: bool) {
        let Some(file) = self.files.get_mut(&id).filter(|file| file.is_open()) else {
            return;
        };
        if !looks {
            return self.stop_looking(now, connection, id);
        }
        if file.looking.is_some() {
            return;
        }
        self.looked += 1;
        file.looking = Some(Looking {
            id: LookId(self.looked),
            subscription: None,
            waits_for_daemon: true,
        });
        if self.server.is_some() {
            self.start_looking(now, connection, id);
        }
    }

    /// Looks again after a failure.
    pub fn retry(&mut self, now: Moment, connection: &mut Connection, id: FileId) {
        let before = self.files.get_mut(&id).and_then(|file| file.looking.take());
        self.look(now, connection, id, true);
        self.end_look(now, connection, before);
    }

    /// Reads it as text, without the byte order mark. This waits for all earlier writes.
    pub fn read_text(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: FileId,
        done: Done<String>,
    ) {
        match self.files.get_mut(&id).filter(|file| file.is_open()) {
            Some(file) => file.jobs.push_back(Job::Text(done)),
            None => done(Err(Trouble::Closed)),
        }
        self.go_on(now, connection, id);
    }

    pub fn read_bytes(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: FileId,
        done: Done<FileRead>,
    ) {
        match self.files.get_mut(&id).filter(|file| file.is_open()) {
            Some(file) => file.jobs.push_back(Job::Bytes(done)),
            None => done(Err(Trouble::Closed)),
        }
        self.go_on(now, connection, id);
    }

    /// Writes it, with a byte order mark if the text had one when it was read. Without `force`,
    /// this only goes over the version that was read or written last.
    pub fn write_text(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: FileId,
        text: &str,
        force: bool,
        done: Done<Version>,
    ) {
        let has_mark = self.files.get(&id).is_some_and(|file| file.has_mark);
        let mark = if has_mark { "\u{feff}" } else { "" };
        let content = Content::Text(format!("{mark}{text}"));
        self.write(now, connection, id, content, force, done);
    }

    pub fn write_bytes(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: FileId,
        bytes: Arc<[u8]>,
        force: bool,
        done: Done<Version>,
    ) {
        self.write(now, connection, id, Content::Bytes(bytes), force, done);
    }

    /// Writes wait until [`OpenFiles::resume`] is called as often as this, for example while the
    /// user is asked whether to discard changes.
    pub fn hold(&mut self, id: FileId) {
        if let Some(file) = self.files.get_mut(&id) {
            file.holds += 1;
        }
    }

    pub fn resume(&mut self, now: Moment, connection: &mut Connection, id: FileId) {
        let Some(file) = self.files.get_mut(&id) else {
            return;
        };
        file.holds = file.holds.saturating_sub(1);
        let waits = file.writing.as_ref().is_some_and(|write| !write.was_sent);
        if file.holds == 0 && waits {
            self.begin_write(now, connection, id);
            self.go_on(now, connection, id);
        }
    }

    /// Takes what is for an open file, and gives back everything else.
    pub fn hear(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        effect: Effect,
    ) -> Option<Effect> {
        match effect {
            Effect::State(State::Connected) => {
                self.server = connection.server().cloned();
                let waits =
                    |file: &OpenFile| file.looking.as_ref().is_some_and(|l| l.waits_for_daemon);
                let waiting = self.files.iter().filter(|(_, file)| waits(file));
                let waiting: Vec<_> = waiting.map(|(id, _)| *id).collect();
                for id in waiting {
                    self.start_looking(now, connection, id);
                }
                return Some(effect);
            }
            Effect::Snapshot(id, ref message) if self.looks.contains_key(&id) => {
                if let SessionOutboundMessage::FsFileSubscribeResponse(answer) = &**message {
                    self.began(now, connection, id, &answer.payload.initial);
                }
            }
            Effect::Update(id, ref message) if self.looks.contains_key(&id) => {
                if let SessionOutboundMessage::FsFileUpdate(update) = &**message {
                    self.observed(now, connection, id, &update.payload.version);
                }
            }
            Effect::Refused(id, failure) if self.looks.contains_key(&id) => {
                // Like the original, a later refusal is not told.
                if let Some(look) = self.looks.remove(&id)
                    && !look.has_begun
                {
                    self.look_failed(look.file, look.id, &failure);
                }
            }
            Effect::Answer(id, answer) => match self.questions.remove(&id) {
                Some(For::Write(file)) => {
                    let answer = answer.map_err(Trouble::from).and_then(|answer| {
                        if let SessionOutboundMessage::FsFileWriteResponse(answer) = &*answer {
                            Ok(answer.payload.result.clone())
                        } else {
                            let kind = "fs.file.write.response".into();
                            Err(Failure::Broken(kind).into())
                        }
                    });
                    self.write_answered(now, connection, file, answer);
                    self.go_on(now, connection, file);
                }
                Some(other) => {
                    self.questions.insert(id, other);
                }
                None => return Some(Effect::Answer(id, answer)),
            },
            Effect::File(id, answer) => match self.questions.remove(&id) {
                Some(purpose) => {
                    let read = answer.and_then(|read| match read {
                        Read::File(file) => Ok(file),
                        Read::Same(_) => Err(refused("File unavailable.")),
                    });
                    self.was_read(now, connection, purpose, read);
                }
                None => return Some(Effect::File(id, answer)),
            },
            other => return Some(other),
        }
        None
    }
}

/// Looking.
impl OpenFiles {
    fn can(&self, feature: &str) -> bool {
        self.server
            .as_ref()
            .is_some_and(|server| server.can(feature))
    }

    fn start_looking(&mut self, now: Moment, connection: &mut Connection, id: FileId) {
        let can_follow = self.can("workspaceFileEditing");
        let Some(file) = self.files.get_mut(&id) else {
            return;
        };
        let Some(looking) = &mut file.looking else {
            return;
        };
        looking.waits_for_daemon = false;
        let look = looking.id;
        if can_follow {
            let request = FileSubscribeRequest {
                r#type: Default::default(),
                cwd: file.workspace.clone(),
                path: file.path.clone(),
                subscription_id: None,
                request_id: String::new(),
            };
            let look = Look {
                file: id,
                id: look,
                whole: file.whole(),
                kind: None,
                has_begun: false,
            };
            self.looks.insert(connection.subscribe(now, request), look);
        } else {
            let question = connection.read_file(now, file.whole());
            self.questions.insert(question, For::About(id, look));
        }
    }

    fn stop_looking(&mut self, now: Moment, connection: &mut Connection, id: FileId) {
        let looking = self.files.get_mut(&id).and_then(|file| file.looking.take());
        self.end_look(now, connection, looking);
    }

    fn end_look(&mut self, now: Moment, connection: &mut Connection, looking: Option<Looking>) {
        // One that did not begin yet ends when it does.
        if let Some(subscription) = looking.and_then(|looking| looking.subscription) {
            self.looks.remove(&subscription);
            connection.unsubscribe(now, subscription);
        }
    }

    /// The file, if somebody still looks at it because of this.
    fn looked_at(&mut self, id: FileId, look: LookId) -> Option<&mut OpenFile> {
        let file = self.files.get_mut(&id)?;
        (file.looking.as_ref()?.id == look).then_some(file)
    }

    fn began(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        subscription: SubscriptionId,
        version: &FileVersion,
    ) {
        let Some(look) = self.looks.get_mut(&subscription) else {
            return;
        };
        if std::mem::replace(&mut look.has_begun, true) {
            // The connection was lost in between.
            return self.observed(now, connection, subscription, version);
        }
        if let FileVersion::Ready(ready) = version
            && ready.kind.is_none()
        {
            let question = connection.read_file(now, look.whole.clone());
            self.questions
                .insert(question, For::Kind(subscription, ready.clone()));
            return;
        }
        self.follow(now, connection, subscription, version);
    }

    /// All is known that a view needs.
    fn follow(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        subscription: SubscriptionId,
        version: &FileVersion,
    ) {
        let Some((file, look)) = self
            .looks
            .get(&subscription)
            .map(|look| (look.file, look.id))
        else {
            return;
        };
        let file = self.looked_at(file, look);
        let Some(looking) = file.and_then(|file| file.looking.as_mut()) else {
            self.looks.remove(&subscription);
            return connection.unsubscribe(now, subscription);
        };
        looking.subscription = Some(subscription);
        self.observed(now, connection, subscription, version);
    }

    fn observed(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        subscription: SubscriptionId,
        version: &FileVersion,
    ) {
        let Some(look) = self.looks.get_mut(&subscription) else {
            return;
        };
        let (file, id) = (look.file, look.id);
        let seen = look.classify(version);
        if self.looked_at(file, id).is_some() {
            self.receive(now, connection, file, seen);
        }
    }

    fn look_failed(&mut self, id: FileId, look: LookId, failure: &Failure) {
        if let Some(file) = self.looked_at(id, look) {
            file.looking = None;
            file.show(Shown::Failed(failure.to_string()));
        }
    }

    fn receive(&mut self, now: Moment, connection: &mut Connection, id: FileId, seen: Shown) {
        let Some(file) = self.files.get_mut(&id) else {
            return;
        };
        file.latest = Some(seen.clone());
        if let Shown::Ready(about) = &seen {
            file.about = Some(about.clone());
            if file.base.is_none() {
                file.adopt(about.into());
            }
            file.show(seen);
        } else if file.about.is_none() {
            file.show(seen);
        }
        self.tell_change(now, connection, id);
    }

    /// Tells of the latest version, if it is another one than those that this read or wrote.
    fn tell_change(&mut self, now: Moment, connection: &mut Connection, id: FileId) {
        let Some(file) = self.files.get_mut(&id) else {
            return;
        };
        // What came during a write can be its own version, so it is looked at afterwards.
        if file.is_writing() || !file.is_open() {
            return;
        }
        match &file.latest {
            Some(Shown::Ready(about)) => {
                let version = about.into();
                file.tell_version(&version);
            }
            Some(Shown::Missing) if !file.is_deleted && !file.confirms_deletion => {
                file.confirms_deletion = true;
                let question = connection.read_file(now, file.whole());
                self.questions.insert(question, For::Deletion(id));
            }
            _ => {}
        }
    }
}

impl Look {
    fn classify(&mut self, version: &FileVersion) -> Shown {
        let ready = match version {
            FileVersion::Ready(ready) => ready,
            FileVersion::Missing(_) => return Shown::Missing,
            FileVersion::Error(error) => return Shown::Failed(error.error.clone()),
        };
        if let (Some(kind), Some(mime)) = (ready.kind, &ready.mime_type)
            && !mime.is_empty()
        {
            let kind = match kind {
                FileVersionReadyKind::Text => FileKind::Text,
                FileVersionReadyKind::Image => FileKind::Image,
                FileVersionReadyKind::Binary => FileKind::Binary,
            };
            self.kind = Some((kind, mime.clone()));
        }
        let Some((kind, mime)) = self.kind.clone() else {
            return Shown::Failed("The file has no kind.".into());
        };
        Shown::Ready(AboutFile {
            path: self.whole.path.clone(),
            kind,
            mime,
            size: whole(ready.size),
            modified_at: ready.modified_at.clone(),
            revision: ready.revision.clone(),
        })
    }
}

/// Reading and writing.
impl OpenFiles {
    fn was_read(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        purpose: For,
        read: Result<FileRead, Failure>,
    ) {
        match purpose {
            For::Kind(subscription, version) => {
                let Some(look) = self.looks.get_mut(&subscription) else {
                    return;
                };
                match read {
                    Ok(read) => {
                        look.kind = Some((read.about.kind, read.about.mime));
                        self.follow(now, connection, subscription, &FileVersion::Ready(version));
                    }
                    // Like the original, this leaves the subscription alone.
                    Err(failure) => {
                        let (file, look) = (look.file, look.id);
                        self.look_failed(file, look, &failure);
                    }
                }
            }
            For::About(id, look) => match read {
                Ok(read) => {
                    if let Some(file) = self.looked_at(id, look) {
                        let path = file.path.clone();
                        let about = AboutFile { path, ..read.about };
                        self.receive(now, connection, id, Shown::Ready(about));
                    }
                }
                Err(failure) => self.look_failed(id, look, &failure),
            },
            For::Deletion(id) => self.confirmed(id, read.ok().as_ref()),
            For::Text(id, done) => {
                let read = self.finish_read(id, read);
                done(read.map(|read| {
                    let text = read.bytes.strip_prefix(BYTE_ORDER_MARK);
                    if let Some(file) = self.files.get_mut(&id) {
                        file.has_mark = text.is_some();
                    }
                    String::from_utf8_lossy(text.unwrap_or(&read.bytes)).into_owned()
                }));
            }
            For::Bytes(id, done) => done(self.finish_read(id, read)),
            // The answer to a write is no file.
            For::Write(_) => {}
        }
    }

    fn confirmed(&mut self, id: FileId, read: Option<&FileRead>) {
        let Some(file) = self.files.get_mut(&id) else {
            return;
        };
        file.confirms_deletion = false;
        if file.is_writing() || file.is_deleted {
            return;
        }
        // A program can delete a file and write it again.
        if let Some(read) = read {
            file.tell_version(&(&read.about).into());
        } else if file.latest == Some(Shown::Missing) {
            file.is_deleted = true;
            file.tell(News::Deleted);
        }
    }

    fn finish_read(
        &mut self,
        id: FileId,
        read: Result<FileRead, Failure>,
    ) -> Result<FileRead, Trouble> {
        let read = read?;
        let file = self.files.get_mut(&id).filter(|file| file.is_open());
        file.ok_or(Trouble::Closed)?.adopt((&read.about).into());
        Ok(read)
    }

    fn write(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: FileId,
        content: Content,
        force: bool,
        done: Done<Version>,
    ) {
        let write = Write {
            content,
            force,
            done,
        };
        match self.files.get_mut(&id) {
            Some(file) => file.jobs.push_back(Job::Write(write)),
            None => (write.done)(Err(Trouble::Closed)),
        }
        self.go_on(now, connection, id);
    }

    /// Does what waits, up to the next write.
    fn go_on(&mut self, now: Moment, connection: &mut Connection, id: FileId) {
        while let Some(file) = self.files.get_mut(&id) {
            if file.writing.is_some() {
                return;
            }
            match file.jobs.pop_front() {
                Some(Job::Text(done)) => {
                    let question = connection.read_file(now, file.whole());
                    self.questions.insert(question, For::Text(id, done));
                }
                Some(Job::Bytes(done)) => {
                    let question = connection.read_file(now, file.whole());
                    self.questions.insert(question, For::Bytes(id, done));
                }
                Some(Job::Write(write)) if !file.is_open() => (write.done)(Err(Trouble::Closed)),
                Some(Job::Write(write)) => {
                    file.writing = Some(Writing {
                        write,
                        was_sent: false,
                        is_second_try: false,
                    });
                    if file.holds == 0 {
                        self.begin_write(now, connection, id);
                    }
                }
                None => {
                    if !file.is_open() {
                        self.files.remove(&id);
                    }
                    return;
                }
            }
        }
    }

    fn begin_write(&mut self, now: Moment, connection: &mut Connection, id: FileId) {
        let Some(file) = self.files.get_mut(&id) else {
            return;
        };
        let Some(writing) = &mut file.writing else {
            return;
        };
        writing.was_sent = true;
        let newest = file.about.as_ref().filter(|_| writing.write.force);
        match newest.map(Version::from).or_else(|| file.base.clone()) {
            Some(expected) => self.send_write(now, connection, id, expected),
            None => self.end_write(now, connection, id, Err(Trouble::Changed)),
        }
    }

    fn send_write(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: FileId,
        expected: Version,
    ) {
        let (can_write, can_write_bytes) =
            (self.can("workspaceFileEditing"), self.can("fileByteWrites"));
        let Some(file) = self.files.get(&id) else {
            return;
        };
        let Some(writing) = &file.writing else {
            return;
        };
        let encoded = match &writing.write.content {
            _ if !can_write => Err("Update the host to edit files."),
            Content::Text(text) => Ok((text.clone(), None)),
            Content::Bytes(_) if !can_write_bytes => Err("Update the host to write binary files."),
            Content::Bytes(bytes) => {
                Ok((base64(bytes), Some(FileWriteRequestContentEncoding::Base64)))
            }
        };
        let (content, content_encoding) = match encoded {
            Ok(encoded) => encoded,
            Err(why) => {
                let failure = Failure::NotAsked(why.into());
                return self.end_write(now, connection, id, Err(failure.into()));
            }
        };
        let request = FileWriteRequest {
            r#type: Default::default(),
            cwd: file.workspace.clone(),
            path: file.path.clone(),
            content,
            content_encoding,
            expected_modified_at: expected.modified_at,
            expected_revision: expected.revision,
            request_id: String::new(),
        };
        self.questions
            .insert(connection.ask(now, request), For::Write(id));
    }

    fn write_answered(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: FileId,
        answer: Result<FileWriteResult, Trouble>,
    ) {
        let Some(file) = self.files.get_mut(&id) else {
            return;
        };
        let outcome = match answer {
            Ok(FileWriteResult::Written(written)) => {
                let version = Version {
                    size: super::whole(written.size),
                    modified_at: written.modified_at,
                    revision: written.revision,
                };
                file.adopt(version.clone());
                Ok(version)
            }
            Ok(FileWriteResult::Error(error)) => Err(refused(&error.error).into()),
            Ok(FileWriteResult::Conflict(conflict)) => match &conflict.version {
                FileVersion::Ready(disk) => {
                    if let Some(writing) = &mut file.writing
                        && writing.write.force
                        && !std::mem::replace(&mut writing.is_second_try, true)
                    {
                        let disk = Version::from(&**disk);
                        return self.send_write(now, connection, id, disk);
                    }
                    Err(Trouble::Changed)
                }
                FileVersion::Missing(_) => Err(Trouble::Deleted),
                FileVersion::Error(_) => Err(Trouble::Changed),
            },
            Err(trouble) => Err(trouble),
        };
        self.end_write(now, connection, id, outcome);
    }

    fn end_write(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: FileId,
        outcome: Result<Version, Trouble>,
    ) {
        let writing = self.files.get_mut(&id).and_then(|file| file.writing.take());
        self.tell_change(now, connection, id);
        if let Some(writing) = writing {
            (writing.write.done)(outcome);
        }
    }
}

impl OpenFile {
    fn is_open(&self) -> bool {
        self.tell.is_some()
    }

    fn is_writing(&self) -> bool {
        self.writing.as_ref().is_some_and(|write| write.was_sent)
    }

    fn whole(&self) -> ReadFile {
        ReadFile::new(&self.workspace, &self.path)
    }

    fn tell(&mut self, news: News) {
        if let Some(tell) = &mut self.tell {
            tell(news);
        }
    }

    fn show(&mut self, shown: Shown) {
        let is_same = match (&self.shown, &shown) {
            (Shown::Ready(before), Shown::Ready(now)) => {
                let what = |about: &AboutFile| (Version::from(about).key(), about.kind);
                what(before) == what(now) && before.mime == now.mime
            }
            (before, now) => before == now,
        };
        if !is_same {
            self.shown = shown.clone();
            self.tell(News::Shown(shown));
        }
    }

    /// This version was read or written here, so nobody has to be told of it.
    fn adopt(&mut self, version: Version) {
        let key = version.key();
        if let Some(about) = &mut self.about
            && Version::from(&*about).key() != key
        {
            about.size = version.size;
            about.modified_at.clone_from(&version.modified_at);
            about.revision.clone_from(&version.revision);
            let shown = Shown::Ready(about.clone());
            self.show(shown);
        }
        self.seen.insert(key);
        self.base = Some(version);
    }

    fn tell_version(&mut self, version: &Version) {
        let is_back = std::mem::take(&mut self.is_deleted);
        if self.seen.insert(version.key()) || is_back {
            self.tell(News::Changed);
        }
    }
}
