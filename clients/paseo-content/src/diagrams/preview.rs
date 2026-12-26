//! What is seen of a diagram whose source changes while an agent writes it.

/// Whether more of the source may come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Streaming,
    Complete,
}

/// The colors to draw with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scheme {
    Light,
    Dark,
}

/// Counts what there was to draw, one after the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Revision(u64);

impl Revision {
    const FIRST: Self = Self(1);

    fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// A picture of a diagram, and what it was drawn from.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn<P> {
    pub source: String,
    pub scheme: Scheme,
    pub picture: P,
}

/// What should be seen now.
#[derive(Debug, Clone, PartialEq)]
pub struct Input<P> {
    pub source: String,
    pub phase: Phase,
    pub scheme: Scheme,
    /// See [`is_safe`](super::is_safe).
    pub is_safe: bool,
    /// The same diagram, if it was drawn before.
    pub known: Option<Drawn<P>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub revision: Revision,
    pub source: String,
    pub scheme: Scheme,
}

/// How a request ended. `None` means that it can't be drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome<P> {
    pub request: Request,
    pub picture: Option<P>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Pending,
    Drawn,
    Failed,
    Rejected,
}

/// A diagram as it is seen. Without a picture, people see its source.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview<P> {
    revision: Revision,
    source: String,
    phase: Phase,
    scheme: Scheme,
    state: State,
    visible: Option<Drawn<P>>,
}

impl<P: Clone> Preview<P> {
    pub fn new(input: Input<P>) -> Self {
        let mut preview = Self {
            revision: Revision::FIRST,
            source: input.source.clone(),
            phase: input.phase,
            scheme: input.scheme,
            state: State::Pending,
            visible: None,
        };
        preview.take(input);
        preview
    }

    /// Whether a change to this would change nothing.
    pub fn is_of(&self, source: &str, phase: Phase, scheme: Scheme) -> bool {
        self.source == source && self.phase == phase && self.scheme == scheme
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// The picture to show. While the source grows, it may be of less of it.
    pub fn visible(&self) -> Option<&Drawn<P>> {
        self.visible.as_ref()
    }

    /// What is still to be drawn.
    pub fn request(&self) -> Option<Request> {
        (self.state == State::Pending).then(|| Request {
            revision: self.revision,
            source: self.source.clone(),
            scheme: self.scheme,
        })
    }

    pub fn change(&mut self, input: Input<P>) {
        if input.source == self.source && input.scheme == self.scheme {
            self.phase = input.phase;
            if self.phase == Phase::Complete && self.state == State::Failed {
                self.visible = None;
            }
            return;
        }
        self.revision = self.revision.next();
        self.take(input);
    }

    fn take(&mut self, input: Input<P>) {
        self.source = input.source;
        self.phase = input.phase;
        self.scheme = input.scheme;
        self.visible = input.known.or(self.visible.take());
        if input.is_safe {
            self.state = State::Pending;
        } else {
            self.state = State::Rejected;
            if self.phase == Phase::Complete {
                self.visible = None;
            }
        }
    }

    pub fn finish(&mut self, outcome: Outcome<P>) {
        let Outcome { request, picture } = outcome;
        let is_current = request.revision == self.revision && request.source == self.source;
        let Some(picture) = picture else {
            if is_current {
                self.state = State::Failed;
                if self.phase == Phase::Complete {
                    self.visible = None;
                }
            }
            return;
        };
        if request.scheme != self.scheme || !is_current && !self.is_newer_part(&request) {
            return;
        }
        if is_current {
            self.state = State::Drawn;
        }
        self.visible = Some(Drawn {
            source: request.source,
            scheme: request.scheme,
            picture,
        });
    }

    /// Whether something drawn too late still shows more than what is seen.
    fn is_newer_part(&self, request: &Request) -> bool {
        let seen = self.visible.as_ref().map(|drawn| drawn.source.len());
        self.phase == Phase::Streaming
            && request.revision < self.revision
            && self.source.starts_with(&request.source)
            && seen.is_none_or(|seen| request.source.len() > seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "flowchart TD\nA --> B";
    const BROKEN: &str = "flowchart TD\nA --";

    fn input(source: &str) -> Input<u8> {
        Input {
            source: source.to_owned(),
            phase: Phase::Streaming,
            scheme: Scheme::Dark,
            is_safe: true,
            known: None,
        }
    }

    fn complete(source: &str) -> Input<u8> {
        Input {
            phase: Phase::Complete,
            ..input(source)
        }
    }

    fn end(preview: &mut Preview<u8>, picture: Option<u8>) {
        let request = preview.request().expect("something to draw");
        preview.finish(Outcome { request, picture });
    }

    fn drawn() -> Preview<u8> {
        let mut preview = Preview::new(input(FIRST));
        end(&mut preview, Some(1));
        preview
    }

    fn seen(preview: &Preview<u8>) -> Option<&str> {
        preview.visible().map(|drawn| drawn.source.as_str())
    }

    #[test]
    fn each_valid_source_is_seen() {
        let mut preview = drawn();
        assert_eq!(seen(&preview), Some(FIRST));
        let more = "flowchart TD\nA --> B\nB --> C";
        preview.change(input(more));
        assert_eq!(seen(&preview), Some(FIRST));
        end(&mut preview, Some(2));
        assert_eq!(seen(&preview), Some(more));
        assert_eq!(preview.state(), State::Drawn);
    }

    #[test]
    fn a_broken_source_leaves_the_last_picture_until_it_is_complete() {
        let mut preview = drawn();
        preview.change(input(BROKEN));
        end(&mut preview, None);
        assert_eq!(preview.state(), State::Failed);
        assert_eq!(seen(&preview), Some(FIRST));
        preview.change(complete(BROKEN));
        assert_eq!(preview.state(), State::Failed);
        assert_eq!(seen(&preview), None);
    }

    #[test]
    fn a_source_that_was_completed_before_it_failed_has_no_picture() {
        let mut preview = drawn();
        preview.change(input(BROKEN));
        preview.change(complete(BROKEN));
        end(&mut preview, None);
        assert_eq!(seen(&preview), None);
    }

    #[test]
    fn what_was_drawn_too_late_counts_only_if_the_source_starts_with_it() {
        let mut preview = Preview::new(input(FIRST));
        let request = preview.request().unwrap();
        let late = Outcome {
            request,
            picture: Some(1),
        };
        preview.change(input("flowchart TD\nA --> C"));
        let before = preview.clone();
        preview.finish(late.clone());
        assert_eq!(preview, before);

        let mut preview = Preview::new(input(FIRST));
        let more = "flowchart TD\nA --> B\nB --";
        preview.change(input(more));
        preview.finish(late);
        assert_eq!(preview.state(), State::Pending);
        assert_eq!(seen(&preview), Some(FIRST));
        assert_eq!(preview.request().unwrap().source, more);
    }

    #[test]
    fn a_source_that_is_not_safe_leaves_the_last_picture_until_it_is_complete() {
        let bad = |phase| Input {
            phase,
            is_safe: false,
            ..input("flowchart TD\nA@{ img: \"https://example.com/x\" }")
        };
        let mut preview = drawn();
        preview.change(bad(Phase::Streaming));
        assert_eq!(preview.state(), State::Rejected);
        assert_eq!(seen(&preview), Some(FIRST));
        assert_eq!(preview.request(), None);
        let mut preview = drawn();
        preview.change(bad(Phase::Complete));
        assert_eq!(seen(&preview), None);
    }

    #[test]
    fn other_colors_are_drawn_again() {
        let mut preview = drawn();
        preview.change(Input {
            scheme: Scheme::Light,
            ..input(FIRST)
        });
        assert_eq!(seen(&preview), Some(FIRST));
        assert_eq!(preview.request().unwrap().scheme, Scheme::Light);
    }
}
