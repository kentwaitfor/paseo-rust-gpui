//! Puts output that comes in many small parts together, so that a client gets fewer frames.

use std::time::Duration;

use tokio::time::Instant;

/// How long output can wait for more. The first after a pause goes out at once, so that typing
/// does not feel slow.
const REST: Duration = Duration::from_millis(5);

#[derive(Debug, Default)]
pub struct Gather {
    waiting: Vec<u8>,
    due: Option<Instant>,
    last: Option<Instant>,
}

impl Gather {
    /// Returns what has to go out now.
    pub fn add(&mut self, output: &[u8], now: Instant) -> Option<Vec<u8>> {
        if output.is_empty() {
            return None;
        }
        self.waiting.extend(output);
        if self.due.is_some() {
            return None;
        }
        if self.last.is_none_or(|last| now >= last + REST) {
            return self.take(now);
        }
        self.due = Some(now + REST);
        None
    }

    /// Returns when it is time to [`Gather::take`] what waits, and never if nothing does.
    pub fn rested(&self) -> impl Future<Output = ()> + use<> {
        let due = self.due;
        async move {
            match due {
                // A new timer only fires when the runtime has nothing else to do, so a program that
                // writes without a pause would keep the client waiting.
                Some(due) if due <= Instant::now() => {}
                Some(due) => tokio::time::sleep_until(due).await,
                None => std::future::pending().await,
            }
        }
    }

    pub fn take(&mut self, now: Instant) -> Option<Vec<u8>> {
        self.due = None;
        if self.waiting.is_empty() {
            return None;
        }
        self.last = Some(now);
        Some(std::mem::take(&mut self.waiting))
    }

    /// Something else just went out, so what follows waits a little.
    pub fn rest(&mut self, now: Instant) {
        self.last = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;

    use super::*;

    #[tokio::test]
    async fn only_the_first_output_after_a_pause_goes_out_at_once() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let mut gather = Gather::default();
        assert_eq!(gather.add(b"", at(0)), None);
        assert_eq!(gather.add(b"a", at(0)).as_deref(), Some(&b"a"[..]));
        assert_eq!(gather.add(b"b", at(1)), None);
        assert_eq!(gather.due, Some(at(6)));
        // What comes later does not put it off, and does not overtake it.
        assert_eq!(gather.add(b"c", at(5)), None);
        assert_eq!(gather.due, Some(at(6)));
        assert_eq!(gather.take(at(6)).as_deref(), Some(&b"bc"[..]));
        assert_eq!(gather.due, None);
        assert_eq!(gather.take(at(7)), None);
        assert_eq!(gather.add(b"d", at(11)).as_deref(), Some(&b"d"[..]));
        gather.rest(at(20));
        assert_eq!(gather.add(b"e", at(21)), None);
        assert_eq!(gather.due, Some(at(26)));
    }

    #[tokio::test]
    async fn what_is_due_does_not_wait_for_a_timer() {
        let mut gather = Gather::default();
        assert_eq!(gather.rested().now_or_never(), None);
        gather.due = Some(Instant::now() + Duration::from_secs(9));
        assert_eq!(gather.rested().now_or_never(), None);
        gather.due = Some(Instant::now());
        assert_eq!(gather.rested().now_or_never(), Some(()));
    }
}
