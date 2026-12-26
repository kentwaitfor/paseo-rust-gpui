//! Where something opens in a wide window: in the pane where the user is, or in one at the right that
//! stays for that.

use crate::tabs::{FileSpot, Subject, Tabs, WantedFile};

/// Something to go to, with the place in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    File(FileSpot),
    /// Everything that changed, at this file if there is one.
    Changes(Option<WantedFile>),
    Other(Subject),
}

/// The user chooses this for each kind of thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpensIn {
    #[default]
    Main,
    Side,
}

/// What a window with room for panes does.
impl Tabs {
    /// Goes to it. If it is open, it stays where it is. If not, it opens in the pane at the side, or in
    /// the one with the tab from which the user came.
    pub fn open_in(&mut self, place: OpensIn, wish: &Wish, from: Option<&Subject>) {
        let subject = self.subject_of(wish);
        let pane = match place {
            // As in the original, the pane comes also for what is open at another place in it.
            OpensIn::Side if !self.is_open_at(wish) => self.paned.ensure_side(),
            OpensIn::Side => None,
            OpensIn::Main => from.and_then(|from| self.paned.pane_of(from)).cloned(),
        };
        if let Some(pane) = pane {
            self.paned.add_in(&pane, subject.clone());
        }
        self.arrive(subject, wish, from);
    }

    fn subject_of(&self, wish: &Wish) -> Subject {
        match wish {
            Wish::File(file) => Subject::File(file.path().into()),
            Wish::Changes(_) => self.changes(),
            Wish::Other(subject) => subject.clone(),
        }
    }

    /// Goes to something that the user picked in a list. It takes the place of a file that is to see
    /// there, or of the changes, so that a look through many files leaves one tab.
    /// `may_go` tells whether a file is saved.
    pub fn look_in(&mut self, place: OpensIn, wish: &Wish, may_go: impl Fn(&str) -> bool) {
        if self.is_open_at(wish) {
            return self.open_in(place, wish, None);
        }
        let pane = match place {
            OpensIn::Main => self.paned.panes().focused().clone(),
            OpensIn::Side => match self.paned.ensure_side() {
                Some(pane) => pane,
                None => return,
            },
        };
        let subject = self.subject_of(wish);
        let shown = self.paned.selected_in(&pane).cloned();
        let gives_way = match (&shown, &subject) {
            (Some(Subject::Changes(_)), Subject::Changes(_)) => true,
            (Some(Subject::File(shown)), Subject::File(_)) => may_go(shown),
            _ => false,
        };
        match shown.filter(|_| gives_way) {
            // The one that is to see goes to the file, whichever is found first.
            Some(Subject::Changes(own)) => {
                let shown = Subject::Changes(own);
                self.go_to(shown.clone());
                return self.point(&shown, wish);
            }
            // The original has the file in two tabs then.
            Some(shown) if shown != subject && self.has(&subject) => {}
            Some(shown) => {
                self.replace(&shown, &subject);
                self.forget(&shown);
            }
            None => {
                let parent = self.paned.selected_in(&pane).cloned();
                self.go_to_in(&pane, &subject);
                if let Some(parent) = parent {
                    self.paned.attach(&subject, &parent);
                }
            }
        }
        self.arrive(subject, wish, None);
    }

    /// Goes to it in the pane at the side. If it is open in another one, it moves there.
    pub fn open_beside(&mut self, wish: &Wish, from: Option<&Subject>) {
        let subject = self.subject_of(wish);
        if let Some(pane) = self.paned.ensure_side() {
            self.go_to_in(&pane, &subject);
        }
        self.arrive(subject, wish, from);
    }

    /// Whether it is open, and the user went to this place in it last.
    fn is_open_at(&self, wish: &Wish) -> bool {
        match wish {
            Wish::File(file) => {
                self.has(&self.subject_of(wish)) && self.lines(file.path()) == file.lines()
            }
            Wish::Changes(file) => self.paned.all().any(|own| match own {
                Subject::Changes(own) => self.changed.get(own) == file.as_ref(),
                _ => false,
            }),
            Wish::Other(subject) => self.has(subject),
        }
    }

    fn arrive(&mut self, subject: Subject, wish: &Wish, from: Option<&Subject>) {
        self.go_to(subject.clone());
        self.point(&subject, wish);
        if let Some(from) = from {
            self.paned.attach(&subject, from);
        }
    }

    fn point(&mut self, subject: &Subject, wish: &Wish) {
        match (wish, subject) {
            (Wish::File(file), _) => self.point_at(file),
            (Wish::Changes(Some(file)), Subject::Changes(own)) => {
                self.changed.insert(own.clone(), file.clone());
            }
            (Wish::Changes(None), Subject::Changes(own)) => drop(self.changed.remove(own)),
            _ => {}
        }
    }
}
