/// What a host can do for a workspace that it does not list any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Help {
    /// It finds one in its archive.
    pub looks_up: bool,
    /// It tells how it would bring one back, and does so.
    pub restores: bool,
}

/// What to ask the host about the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    /// Whether it is in the archive, and since when.
    LookUp,
    /// Whether it can come back.
    Inspect,
}

/// What the host says of bringing the workspace back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Restorable(Restorable),
    /// In a way that this app does not know.
    Unknown,
    /// With the reason.
    Impossible(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restorable {
    pub name: String,
    /// Only if the host has to make its worktree again.
    pub branch: Option<String>,
}

/// What there is to see in place of the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    /// The host has not said enough yet.
    Loading,
    /// The host knows nothing of it.
    Missing,
    /// The host is too old to bring it back.
    NeedsUpdate,
    Archived(Restorable, Return),
    /// It can't come back, and this is why.
    Impossible(String),
    /// The app is too old to bring it back.
    TooNew,
    /// The host could not tell.
    Failed(String),
}

/// How far the workspace is on its way back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Return {
    Possible,
    Going,
    Failed(String),
}

/// A workspace that is open although the host does not list it. It may be archived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gone {
    /// The user came for one of its agents, so it has been there once.
    has_agent: bool,
    looked_up: Step<Option<i64>>,
    inspected: Step<Verdict>,
    back: Return,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step<T> {
    Open,
    Asked,
    Done(T),
    Failed(String),
}

impl<T> Step<T> {
    fn answer(&mut self, answer: Result<T, String>) {
        *self = match answer {
            Ok(answer) => Self::Done(answer),
            Err(why) => Self::Failed(why),
        };
    }

    /// Whether it has to be asked now. Then it is.
    fn begin(&mut self) -> bool {
        let is_open = matches!(self, Self::Open);
        if is_open {
            *self = Self::Asked;
        }
        is_open
    }

    fn forget_failure(&mut self) {
        if matches!(self, Self::Failed(_)) {
            *self = Self::Open;
        }
    }
}

impl Gone {
    pub const fn new(has_agent: bool) -> Self {
        Self {
            has_agent,
            looked_up: Step::Open,
            inspected: Step::Open,
            back: Return::Possible,
        }
    }

    /// What to ask the host now. It has to be connected.
    pub fn take_question(&mut self, help: Help) -> Option<Question> {
        if help.looks_up && self.looked_up.begin() {
            return Some(Question::LookUp);
        }
        let inspects = help.restores && self.is_worth_it(help);
        (inspects && self.inspected.begin()).then_some(Question::Inspect)
    }

    /// Whether to ask how it could come back.
    fn is_worth_it(&self, help: Help) -> bool {
        self.has_agent
            || help.looks_up && matches!(self.looked_up, Step::Done(Some(_)) | Step::Failed(_))
    }

    /// When it was archived, in milliseconds since 1970, if it was.
    pub fn looked_up(&mut self, answer: Result<Option<i64>, String>) {
        self.looked_up.answer(answer);
    }

    pub fn inspected(&mut self, answer: Result<Verdict, String>) {
        self.inspected.answer(answer);
    }

    /// The host is there again, so what failed can be asked once more.
    pub fn reconnected(&mut self) {
        self.looked_up.forget_failure();
        self.inspected.forget_failure();
    }

    /// The user wants to know again whether it can come back.
    pub fn retry(&mut self) {
        self.inspected.forget_failure();
    }

    /// Whether the host has to bring it back now.
    pub fn bring_back(&mut self) -> bool {
        let can = matches!(self.inspected, Step::Done(Verdict::Restorable(_)))
            && self.back != Return::Going;
        if can {
            self.back = Return::Going;
        }
        can
    }

    /// The workspace may be there before the host says so.
    pub fn came_back(&mut self, answer: Result<(), String>) {
        self.back = match answer {
            Ok(()) => Return::Possible,
            Err(why) => Return::Failed(why),
        };
    }

    pub fn is_coming_back(&self) -> bool {
        self.back == Return::Going
    }

    pub const fn archived_at(&self) -> Option<i64> {
        match self.looked_up {
            Step::Done(at) => at,
            Step::Open | Step::Asked | Step::Failed(_) => None,
        }
    }

    pub fn page(&self, help: Help) -> Page {
        if !self.is_worth_it(help) {
            let is_looking = help.looks_up && matches!(self.looked_up, Step::Open | Step::Asked);
            return if is_looking {
                Page::Loading
            } else {
                Page::Missing
            };
        }
        if !help.restores {
            return Page::NeedsUpdate;
        }
        match &self.inspected {
            Step::Open | Step::Asked => Page::Loading,
            Step::Failed(why) => Page::Failed(why.clone()),
            Step::Done(Verdict::Restorable(own)) => Page::Archived(own.clone(), self.back.clone()),
            Step::Done(Verdict::Unknown) => Page::TooNew,
            Step::Done(Verdict::Impossible(why)) => Page::Impossible(why.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Help = Help {
        looks_up: true,
        restores: true,
    };

    fn restorable() -> Restorable {
        Restorable {
            name: "old".into(),
            branch: None,
        }
    }

    fn archived() -> Gone {
        let mut gone = Gone::new(false);
        assert_eq!(gone.take_question(ALL), Some(Question::LookUp));
        assert_eq!(gone.take_question(ALL), None, "it waits for the answer");
        assert_eq!(gone.page(ALL), Page::Loading);
        gone.looked_up(Ok(Some(7)));
        assert_eq!(gone.take_question(ALL), Some(Question::Inspect));
        assert_eq!(gone.page(ALL), Page::Loading);
        gone
    }

    #[test]
    fn one_from_the_archive_comes_back() {
        let mut gone = archived();
        assert!(!gone.bring_back(), "nobody knows whether it can");
        gone.inspected(Ok(Verdict::Restorable(restorable())));
        assert_eq!(gone.archived_at(), Some(7));
        let page = |back| Page::Archived(restorable(), back);
        assert_eq!(gone.page(ALL), page(Return::Possible));
        assert!(gone.bring_back());
        assert!(!gone.bring_back(), "only once");
        assert_eq!(gone.page(ALL), page(Return::Going));
        gone.came_back(Err("no".into()));
        assert_eq!(gone.page(ALL), page(Return::Failed("no".into())));
        assert!(gone.bring_back());
        gone.came_back(Ok(()));
        assert!(!gone.is_coming_back());
    }

    #[test]
    fn one_that_the_host_does_not_know_is_missing() {
        let mut gone = Gone::new(false);
        gone.take_question(ALL);
        gone.looked_up(Ok(None));
        assert_eq!(gone.take_question(ALL), None);
        assert_eq!(gone.page(ALL), Page::Missing);
        let old = Help {
            looks_up: false,
            ..ALL
        };
        assert_eq!(Gone::new(false).page(old), Page::Missing);
    }

    #[test]
    fn who_came_for_an_agent_learns_whether_it_can_come_back() {
        let mut gone = Gone::new(true);
        gone.take_question(ALL);
        assert_eq!(gone.take_question(ALL), Some(Question::Inspect));
        gone.looked_up(Ok(None));
        gone.inspected(Ok(Verdict::Impossible("Its folder is gone".into())));
        assert_eq!(
            gone.page(ALL),
            Page::Impossible("Its folder is gone".into())
        );
        gone.inspected(Ok(Verdict::Unknown));
        assert_eq!(gone.page(ALL), Page::TooNew);
        let old = Help {
            restores: false,
            ..ALL
        };
        assert_eq!(Gone::new(true).page(old), Page::NeedsUpdate);
    }

    #[test]
    fn what_failed_can_be_asked_again() {
        let mut gone = Gone::new(false);
        gone.take_question(ALL);
        gone.looked_up(Err("away".into()));
        assert_eq!(gone.take_question(ALL), Some(Question::Inspect));
        gone.inspected(Err("away".into()));
        assert_eq!(gone.page(ALL), Page::Failed("away".into()));
        gone.retry();
        assert_eq!(gone.take_question(ALL), Some(Question::Inspect));
        gone.inspected(Err("away".into()));
        gone.reconnected();
        assert_eq!(gone.take_question(ALL), Some(Question::LookUp));
    }
}
