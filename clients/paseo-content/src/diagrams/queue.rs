//! Which source of a growing diagram is drawn next. One is drawn at a time.

use super::preview::Request;

/// Until something was drawn, every source that ends with a line gets its turn, so that a first
/// picture comes soon. After that, only the newest one does.
#[derive(Debug, Default)]
pub struct Queue {
    has_drawn: bool,
    current: Option<Request>,
    waiting: Vec<Request>,
}

impl Queue {
    /// Something should be drawn. Returns what to draw now.
    #[must_use]
    pub fn add(&mut self, request: Request) -> Option<Request> {
        let revision = request.revision;
        let mut known = self.current.iter().chain(&self.waiting);
        if known.any(|known| known.revision == revision) {
            return None;
        }
        match self.waiting.last_mut() {
            Some(last) if self.has_drawn || !ends_a_line(&last.source) => *last = request,
            _ => self.waiting.push(request),
        }
        self.next()
    }

    /// The current one ended. Returns what to draw now.
    #[must_use]
    pub fn finish(&mut self, is_drawn: bool) -> Option<Request> {
        self.current = None;
        if is_drawn {
            self.has_drawn = true;
            let older = self.waiting.len().saturating_sub(1);
            self.waiting.drain(..older);
        }
        self.next()
    }

    fn next(&mut self) -> Option<Request> {
        if self.current.is_some() || self.waiting.is_empty() {
            return None;
        }
        self.current = Some(self.waiting.remove(0));
        self.current.clone()
    }
}

fn ends_a_line(source: &str) -> bool {
    source.ends_with('\n') && source.trim().contains('\n')
}

#[cfg(test)]
mod tests {
    use super::super::preview::{Input, Phase, Preview, Scheme};
    use super::*;

    /// Requests for these sources, one after the other.
    fn requests(sources: &[&str]) -> Vec<Request> {
        let input = |source: &&str| Input::<()> {
            source: (*source).to_owned(),
            phase: Phase::Streaming,
            scheme: Scheme::Dark,
            is_safe: true,
            known: None,
        };
        let mut preview = Preview::new(input(&"start"));
        let of = |source| {
            preview.change(input(source));
            preview.request().expect("something to draw")
        };
        sources.iter().map(of).collect()
    }

    fn source(request: Option<Request>) -> Option<String> {
        request.map(|request| request.source)
    }

    #[test]
    fn whole_lines_wait_until_the_first_picture() {
        let mut queue = Queue::default();
        let sources = ["a", "a\nb", "a\nb\n", "a\nb\nc", "a\nb\nc\nd"];
        let mut requests = requests(&sources).into_iter();
        assert_eq!(source(queue.add(requests.next().unwrap())).unwrap(), "a");
        for request in requests {
            assert_eq!(queue.add(request), None);
        }
        assert_eq!(source(queue.finish(false)).unwrap(), "a\nb\n");
        assert_eq!(source(queue.finish(false)).unwrap(), "a\nb\nc\nd");
        assert_eq!(queue.finish(true), None);
    }

    #[test]
    fn after_the_first_picture_only_the_newest_counts() {
        let mut queue = Queue::default();
        let mut requests = requests(&["a", "a\nb\n", "a\nb\nc\n", "a\nb\nc\nd\n"]).into_iter();
        let _ = queue.add(requests.next().unwrap());
        let _ = queue.add(requests.next().unwrap());
        let _ = queue.add(requests.next().unwrap());
        assert_eq!(source(queue.finish(true)).unwrap(), "a\nb\nc\n");
        assert_eq!(queue.add(requests.next().unwrap()), None);
        assert_eq!(source(queue.finish(true)).unwrap(), "a\nb\nc\nd\n");
    }

    #[test]
    fn the_same_request_counts_once() {
        let mut queue = Queue::default();
        let request = requests(&["a"]).remove(0);
        assert!(queue.add(request.clone()).is_some());
        assert_eq!(queue.add(request), None);
    }
}
