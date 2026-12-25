//! Something that is asked for once and then kept, by the rules of the library that Paseo's app
//! uses for this.

use std::sync::Arc;
use std::time::Duration;

use crate::connection::QuestionId;
use crate::questions::Failure;

/// How often it is asked for again after a failure, before the user hears of it.
const RETRIES: u32 = 3;

/// What there is to see of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Fetched<T> {
    /// The last one that came. It stays while it is asked for again, and after a failure.
    pub value: Option<Arc<T>>,
    /// The client asks for it, or waits to ask again after a failure.
    pub is_loading: bool,
    /// Why it could not be had, once the client gave up.
    pub failure: Option<Failure>,
}

impl<T> Default for Fetched<T> {
    fn default() -> Self {
        Self {
            value: None,
            is_loading: false,
            failure: None,
        }
    }
}

impl<T> Fetched<T> {
    /// It is on its way for the first time, so there is nothing to show meanwhile.
    pub fn is_first(&self) -> bool {
        self.is_loading && self.value.is_none()
    }
}

/// One of them, with what is known about how it comes.
#[derive(Debug)]
pub(super) struct Slot<T> {
    pub shown: Fetched<T>,
    /// It may have changed since.
    pub is_old: bool,
    pub watchers: usize,
    attempt: Option<Attempt>,
}

#[derive(Debug, Default)]
struct Attempt {
    /// `None` while it waits to ask again.
    question: Option<QuestionId>,
    failures: u32,
    last: Option<Failure>,
    /// Nobody watches any more, so one more failure is the last.
    gives_up: bool,
}

/// What follows from an answer.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    Settled,
    AskAgainIn(Duration),
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            shown: Fetched::default(),
            is_old: false,
            watchers: 0,
            attempt: None,
        }
    }
}

impl<T: PartialEq> Slot<T> {
    pub fn is_idle(&self) -> bool {
        self.attempt.is_none()
    }

    pub fn needs_asking(&self) -> bool {
        self.shown.value.is_none() || self.is_old
    }

    /// The question that is on its way.
    pub fn question(&self) -> Option<QuestionId> {
        self.attempt.as_ref()?.question
    }

    /// Goes on with what already runs. `false` if nothing does.
    pub fn join(&mut self) -> bool {
        match &mut self.attempt {
            Some(attempt) => {
                attempt.gives_up = false;
                true
            }
            None => false,
        }
    }

    /// Starts from the beginning with this question, which can be one that is on its way already.
    pub fn start(&mut self, question: QuestionId) {
        self.attempt = Some(Attempt {
            question: Some(question),
            ..Attempt::default()
        });
        self.shown.is_loading = true;
        if self.shown.value.is_none() {
            self.shown.failure = None;
        }
    }

    pub fn asked_again(&mut self, question: QuestionId) {
        if let Some(attempt) = &mut self.attempt {
            attempt.question = Some(question);
        }
    }

    pub fn unwatch(&mut self) {
        self.watchers = self.watchers.saturating_sub(1);
        if self.watchers == 0 {
            self.give_up();
        }
    }

    /// One more failure is the last.
    pub fn give_up(&mut self) {
        if let Some(attempt) = &mut self.attempt {
            attempt.gives_up = true;
        }
    }

    /// Nothing is left of it, and nobody waits for it.
    pub fn is_unknown(&self) -> bool {
        self.watchers == 0 && self.is_idle() && self.shown == Fetched::default()
    }

    /// Takes one that the daemon sent by itself. An answer that is on its way still replaces it.
    pub fn put(&mut self, value: T) {
        if self.shown.value.as_deref() != Some(&value) {
            self.shown.value = Some(Arc::new(value));
        }
        self.shown.failure = None;
        self.is_old = false;
    }

    pub fn hear(&mut self, answer: Result<T, Failure>) -> Next {
        let failure = match answer {
            Ok(value) => {
                self.put(value);
                self.settle();
                return Next::Settled;
            }
            Err(failure) => failure,
        };
        if let Some(attempt) = &mut self.attempt
            && !attempt.gives_up
            && attempt.failures < RETRIES
        {
            let wait = Duration::from_secs(1 << attempt.failures);
            attempt.failures += 1;
            attempt.question = None;
            attempt.last = Some(failure);
            return Next::AskAgainIn(wait);
        }
        self.fail(failure);
        Next::Settled
    }

    /// The wait after a failure is over. `true` to ask again now.
    pub fn is_due(&mut self) -> bool {
        match self.attempt.take_if(|attempt| attempt.gives_up) {
            Some(Attempt {
                last: Some(failure),
                ..
            }) => {
                self.fail(failure);
                false
            }
            _ => self.attempt.is_some(),
        }
    }

    fn fail(&mut self, failure: Failure) {
        self.shown.failure = Some(failure);
        self.is_old = true;
        self.settle();
    }

    fn settle(&mut self) {
        self.attempt = None;
        self.shown.is_loading = false;
    }
}
