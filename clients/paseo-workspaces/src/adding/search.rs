//! What a daemon finds while somebody types.

use crate::key::HostId;

/// What to ask a daemon for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub host: HostId,
    pub text: String,
}

/// What came of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer<T> {
    /// It can say what went wrong and still have found something.
    Found(Vec<T>, Option<String>),
    /// There was no answer that can be used.
    Failed,
}

/// The latest question and the answer to show.
#[derive(Debug, Clone)]
pub struct Search<T> {
    /// What the user typed when they last paused.
    paused_at: String,
    asked: Option<Question>,
    has_failed: bool,
    answer: Option<(Question, Vec<T>, Option<String>)>,
}

impl<T> Default for Search<T> {
    fn default() -> Self {
        Self {
            paused_at: String::new(),
            asked: None,
            has_failed: false,
            answer: None,
        }
    }
}

/// How a search goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Findings<'a, T> {
    /// Until there is an answer about what is typed now, those of the one before.
    pub found: &'a [T],
    pub is_pending: bool,
    pub problem: Option<&'a str>,
}

impl<T> Findings<'_, T> {
    pub(super) const NOTHING: Self = Self {
        found: &[],
        is_pending: false,
        problem: None,
    };
}

impl<T> Search<T> {
    /// How long the user has to pause before the daemon is asked.
    pub const PAUSE: std::time::Duration = std::time::Duration::from_millis(250);

    /// The user has typed this and nothing more for [`Self::PAUSE`].
    pub fn pause(&mut self, typed: &str) {
        typed.clone_into(&mut self.paused_at);
    }

    /// What to ask now, if it is not asked already.
    pub fn ask(&mut self, host: &HostId) -> Option<Question> {
        let question = Question {
            host: host.clone(),
            text: self.paused_at.clone(),
        };
        if self.asked.as_ref() == Some(&question) {
            return None;
        }
        self.has_failed = false;
        self.asked = Some(question.clone());
        Some(question)
    }

    /// An answer to an earlier question changes nothing.
    pub fn answer(&mut self, question: Question, answer: Answer<T>) {
        if self.asked.as_ref() != Some(&question) {
            return;
        }
        match answer {
            Answer::Found(found, problem) => self.answer = Some((question, found, problem)),
            Answer::Failed => self.has_failed = true,
        }
    }

    /// What to show while the user has typed this. `failed` is what to say if there was no answer.
    pub fn findings<'a>(&'a self, host: &HostId, typed: &str, failed: &'a str) -> Findings<'a, T> {
        if self.has_failed {
            let is_current = typed == self.paused_at;
            return Findings {
                is_pending: !is_current,
                problem: is_current.then_some(failed),
                ..Findings::NOTHING
            };
        }
        let answer = self.answer.as_ref();
        match answer.filter(|(question, ..)| question.host == *host) {
            Some((question, found, problem)) if question.text == typed => Findings {
                found,
                is_pending: false,
                problem: problem.as_deref(),
            },
            Some((_, found, None)) => Findings {
                found,
                is_pending: true,
                problem: None,
            },
            _ => Findings {
                is_pending: true,
                ..Findings::NOTHING
            },
        }
    }
}
