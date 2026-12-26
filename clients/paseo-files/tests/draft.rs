//! Writes in a file whose disk is far away, slow, and changed by others.

use std::collections::VecDeque;
use std::sync::Arc;

use paseo_files::Draft;
use paseo_files::draft::{
    Conflict, Contents, News, NotRead, NotWritten, Over, Reading, Status, Version, Wish, Write,
};

/// What is on its way to the disk, or back.
enum Sent {
    Read(Reading),
    Contents(Reading, Result<Contents, NotRead>),
    Write(Write),
    Written(Result<Version, NotWritten>),
    News(News),
}

struct Person {
    draft: Draft,
    file: Option<Vec<u8>>,
    changes: u64,
    /// In the order in which they arrive.
    asked: VecDeque<Sent>,
    told: VecDeque<Sent>,
    waits: bool,
    /// What others wrote and this replaced without a question.
    replaced: Vec<Vec<u8>>,
    /// Who wrote what is there now.
    is_foreign: bool,
    seen: Option<u64>,
}

impl Person {
    fn opens(content: &[u8]) -> Self {
        let mut person = Self::asks_for(Some(content));
        person.settle();
        person
    }

    fn asks_for(content: Option<&[u8]>) -> Self {
        let mut person = Self {
            draft: Draft::open(),
            file: content.map(<[u8]>::to_vec),
            changes: 1,
            asked: VecDeque::new(),
            told: VecDeque::new(),
            waits: false,
            replaced: vec![],
            is_foreign: true,
            seen: None,
        };
        person.does(|_| {});
        person
    }

    fn version(&self) -> Version {
        Version {
            modified_at: self.changes.to_string(),
            revision: None,
        }
    }

    fn does(&mut self, change: impl FnOnce(&mut Draft)) {
        change(&mut self.draft);
        for wish in self.draft.take_wishes() {
            match wish {
                Wish::Read(reading) => self.asked.push_back(Sent::Read(reading)),
                Wish::Write(write) => self.asked.push_back(Sent::Write(write)),
                Wish::Wait => self.waits = true,
                Wish::StopWaiting => self.waits = false,
            }
        }
    }

    fn types(&mut self, lines: &str) {
        self.does(|draft| draft.edit(lines));
    }

    fn pauses(&mut self) {
        if std::mem::take(&mut self.waits) {
            self.does(Draft::save);
        }
    }

    /// Somebody else does it.
    fn changes(&mut self, content: Option<&[u8]>) {
        self.file = content.map(<[u8]>::to_vec);
        self.changes += 1;
        self.is_foreign = true;
        let news = match content {
            Some(_) => News::Changed(self.version()),
            None => News::Deleted,
        };
        self.told.push_back(Sent::News(news));
    }

    /// The disk answers the first thing that arrived.
    fn answers(&mut self) -> bool {
        let Some(sent) = self.asked.pop_front() else {
            return false;
        };
        let answer = match sent {
            Sent::Read(reading) => {
                let contents = self.file.clone().map(|bytes| Contents {
                    bytes: bytes.into(),
                    version: self.version(),
                });
                self.seen = contents.is_some().then_some(self.changes);
                Sent::Contents(reading, contents.ok_or(NotRead::Missing))
            }
            Sent::Write(write) => Sent::Written(self.written(&write)),
            _ => unreachable!("only questions are asked"),
        };
        self.told.push_back(answer);
        if let Some(Sent::Written(Ok(version))) = self.told.back() {
            self.told
                .push_back(Sent::News(News::Changed(version.clone())));
        }
        true
    }

    fn written(&mut self, write: &Write) -> Result<Version, NotWritten> {
        let Some(before) = &self.file else {
            return Err(NotWritten::Deleted);
        };
        if let Over::Version(version) = &write.over {
            if *version != self.version() {
                return Err(NotWritten::Changed);
            }
            if self.is_foreign && self.seen != Some(self.changes) {
                self.replaced.push(before.clone());
            }
        }
        self.file = Some(write.text.as_bytes().to_vec());
        self.is_foreign = false;
        self.changes += 1;
        Ok(self.version())
    }

    fn hears(&mut self) -> bool {
        let Some(sent) = self.told.pop_front() else {
            return false;
        };
        self.does(|draft| match sent {
            Sent::Contents(reading, answer) => draft.read(reading, answer),
            Sent::Written(answer) => draft.written(answer),
            Sent::News(news) => draft.hear(news),
            _ => unreachable!("only answers are told"),
        });
        true
    }

    fn settle(&mut self) {
        while self.answers() || self.hears() {}
    }

    fn disk(&self) -> &str {
        str::from_utf8(self.file.as_deref().unwrap_or(b"nothing")).unwrap()
    }

    fn is(&self, status: &Status, text: &str) {
        let own: Arc<str> = text.into();
        assert_eq!((self.draft.status(), self.draft.text()), (status, &own));
    }
}

const CHANGED: Status = Status::Conflict(Conflict::Changed);
const DELETED: Status = Status::Conflict(Conflict::Deleted);

#[test]
fn it_is_read_first() {
    let mut person = Person::asks_for(Some(b"first\n"));
    person.types("too early");
    person.is(&Status::Loading, "");
    person.settle();
    person.is(&Status::Clean, "first\n");
    assert!(!person.draft.is_modified());

    let mut person = Person::asks_for(None);
    person.settle();
    person.is(&Status::Unread("File not found".into()), "");
    person.changes(Some(b"there"));
    person.settle();
    person.is(&Status::Clean, "there");
}

#[test]
fn it_is_saved_after_a_pause() {
    let mut person = Person::opens(b"first\n");
    person.types("draft\n");
    person.is(&Status::Dirty, "draft\n");
    person.types("first\n");
    person.is(&Status::Clean, "first\n");
    assert!(!person.waits);
    person.types("latest\n");
    person.pauses();
    person.is(&Status::Saving, "latest\n");
    person.settle();
    person.is(&Status::Clean, "latest\n");
    assert_eq!(person.disk(), "latest\n");
    assert!(person.asked.is_empty(), "it knows its own version");
}

#[test]
fn what_is_typed_while_it_is_saved_is_saved_next() {
    let mut person = Person::opens(b"first\n");
    person.types("saved\n");
    person.does(Draft::save);
    person.types("newer\n");
    person.is(&Status::Dirty, "newer\n");
    // The connection is so slow that the next pause is over before.
    person.pauses();
    person.types("newest\n");
    person.pauses();
    assert_eq!(person.asked.len(), 1);
    person.settle();
    person.is(&Status::Clean, "newest\n");
    assert_eq!(person.disk(), "newest\n");
}

#[test]
fn going_back_while_it_is_saved_is_saved_too() {
    let mut person = Person::opens(b"first\n");
    person.types("second\n");
    person.does(Draft::save);
    person.types("first\n");
    assert_eq!(&*person.draft.rest().unwrap().text, "first\n");
    person.settle();
    person.is(&Status::Dirty, "first\n");
    person.pauses();
    person.settle();
    assert_eq!(person.disk(), "first\n");
}

#[test]
fn lines_end_as_they_did() {
    let mut person = Person::opens("\u{feff}a\r\nb\n".as_bytes());
    assert_eq!(person.draft.lines(), "a\nb\n");
    person.is(&Status::Clean, "a\r\nb\n");
    person.types("c\nd\n");
    person.pauses();
    person.settle();
    assert_eq!(person.disk(), "\u{feff}c\r\nd\r\n");
}

#[test]
fn a_text_that_nobody_changed_follows_the_disk() {
    let mut person = Person::opens(b"first\n");
    person.changes(Some(b"other\r\n"));
    person.settle();
    person.is(&Status::Clean, "other\r\n");
    person.types("mine\n");
    person.pauses();
    person.settle();
    assert_eq!(person.disk(), "mine\r\n");
}

#[test]
fn the_person_chooses_between_two_texts() {
    for overwrites in [true, false] {
        let mut person = Person::opens(b"first\n");
        person.types("mine\n");
        person.changes(Some(b"other\n"));
        person.settle();
        person.is(&CHANGED, "mine\n");
        person.types("mine too\n");
        person.is(&CHANGED, "mine too\n");
        assert!(!person.waits);
        assert_eq!(person.draft.rest(), None);
        person.does(if overwrites {
            Draft::overwrite
        } else {
            Draft::reload
        });
        person.settle();
        let text = if overwrites { "mine too\n" } else { "other\n" };
        person.is(&Status::Clean, text);
        assert_eq!(person.disk(), text);
    }
}

#[test]
fn what_is_typed_after_the_choice_is_not_given_up() {
    let mut person = Person::opens(b"first\n");
    person.types("mine\n");
    person.changes(Some(b"other\n"));
    person.settle();
    person.does(Draft::reload);
    person.types("mine again\n");
    person.settle();
    person.is(&CHANGED, "mine again\n");
}

#[test]
fn saving_finds_a_change_that_nobody_told() {
    let mut person = Person::opens(b"first\n");
    person.changes(Some(b"other\n"));
    let news = person.told.pop_back().unwrap();
    person.types("mine\n");
    person.pauses();
    person.settle();
    person.is(&CHANGED, "mine\n");
    assert_eq!(person.disk(), "other\n");
    // The news come late.
    person.told.push_back(news);
    person.settle();
    person.is(&CHANGED, "mine\n");
}

#[test]
fn a_change_back_ends_the_conflict() {
    let mut person = Person::opens(b"first\n");
    person.types("mine\n");
    person.changes(Some(b"other\n"));
    person.settle();
    person.changes(Some(b"first\n"));
    person.settle();
    person.is(&Status::Dirty, "mine\n");
    person.pauses();
    person.settle();
    assert_eq!(person.disk(), "mine\n");
}

#[test]
fn a_deleted_file_leaves_the_text() {
    let mut person = Person::opens(b"first\n");
    person.types("mine\n");
    person.changes(None);
    person.settle();
    person.is(&DELETED, "mine\n");
    assert!(!person.waits);
    // The same without having heard of it.
    let mut person = Person::opens(b"first\n");
    person.types("mine\n");
    person.file = None;
    person.pauses();
    person.settle();
    person.is(&DELETED, "mine\n");
}

#[test]
fn a_file_that_is_deleted_for_a_moment_is_not_gone() {
    let mut person = Person::opens(b"first\n");
    person.changes(None);
    person.changes(Some(b"second\n"));
    person.settle();
    person.is(&Status::Clean, "second\n");
}

#[test]
fn a_change_while_it_is_saved_is_found_afterwards() {
    let mut person = Person::opens(b"first\n");
    person.types("mine\n");
    person.pauses();
    person.answers();
    person.types("mine too\n");
    person.changes(Some(b"other\n"));
    person.settle();
    person.is(&CHANGED, "mine too\n");
}

#[test]
fn an_old_answer_does_not_undo_what_was_saved() {
    let mut person = Person::opens(b"first\n");
    // It asks what the disk has, and saves before it hears that.
    person.types("mine\n");
    person.does(|draft| draft.hear(News::Deleted));
    person.pauses();
    person.settle();
    person.is(&Status::Clean, "mine\n");
    assert_eq!(person.disk(), "mine\n");
}

#[test]
fn a_problem_is_told_and_the_next_letter_tries_again() {
    let mut person = Person::opens(b"first\n");
    person.types("mine\n");
    person.pauses();
    person.asked.clear();
    person.does(|draft| draft.written(Err(NotWritten::Failed("disk full".into()))));
    person.is(&Status::Unsaved("disk full".into()), "mine\n");
    assert_eq!(&*person.draft.rest().unwrap().text, "mine\n");
    person.types("mine too\n");
    person.pauses();
    person.settle();
    assert_eq!(person.disk(), "mine too\n");
}

#[test]
fn nothing_is_sent_while_it_is_held() {
    let mut person = Person::opens(b"first\n");
    person.types("mine\n");
    person.does(Draft::hold);
    person.pauses();
    assert!(person.asked.is_empty());
    person.types("mine too\n");
    person.pauses();
    assert_eq!(&*person.draft.rest().unwrap().text, "mine too\n");
    person.does(Draft::let_go);
    person.settle();
    person.is(&Status::Clean, "mine too\n");
    assert_eq!(person.disk(), "mine too\n");
}

/// Whatever comes in whatever order, the last text is on the disk, or here with a conflict that says so, and no text of
/// somebody else is replaced that was not seen here.
#[test]
fn nothing_that_was_typed_gets_lost() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = move |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let (mut saved, mut conflicts) = (0, 0);
    for round in 0..20_000 {
        let mut person = Person::opens(b"start");
        let mut typed = "start".to_owned();
        for step in 0..random(30) {
            match random(12) {
                0..3 => {
                    typed = format!("typed {step}");
                    person.types(&typed);
                }
                3 => {
                    typed = "start".into();
                    person.types(&typed);
                }
                4..6 => person.pauses(),
                6..8 => _ = person.answers(),
                8..10 => _ = person.hears(),
                10 => {
                    let other = format!("other {step}");
                    let file = (random(4) > 0).then_some(other.as_bytes());
                    person.changes(file);
                }
                _ => {
                    // The connection breaks, before or after it was written.
                    if let Some(Sent::Write(_)) = person.asked.front() {
                        let write = person.asked.pop_front();
                        if let Some(Sent::Write(write)) = write
                            && random(2) > 0
                            && person.written(&write).is_ok()
                        {
                            let version = person.version();
                            person.told.push_back(Sent::News(News::Changed(version)));
                        }
                        let problem = NotWritten::Failed("no connection".into());
                        person.told.push_front(Sent::Written(Err(problem)));
                    }
                }
            }
            if !person.draft.is_modified() {
                typed = person.draft.text().to_string();
            }
            assert_eq!(**person.draft.text(), *typed, "round {round}");
        }
        for _ in 0..5 {
            person.settle();
            person.pauses();
        }
        assert_eq!(person.replaced, Vec::<Vec<u8>>::new(), "round {round}");
        match person.draft.status() {
            Status::Clean => {
                saved += 1;
                assert_eq!(person.disk(), &**person.draft.text(), "round {round}");
            }
            Status::Conflict(_) => conflicts += 1,
            Status::Unsaved(_) => assert!(person.draft.rest().is_some()),
            other => panic!("round {round} ends as {other:?}"),
        }
    }
    assert!(saved > 1000 && conflicts > 1000, "{saved} {conflicts}");
}
