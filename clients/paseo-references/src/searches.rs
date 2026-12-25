//! What was asked for, and what was found.

use std::collections::HashMap;
use std::time::Duration;

use paseo_client::references::Found;

/// As long as this, an answer is as good as new.
const FRESH: Duration = Duration::from_secs(30);
/// After this it is not worth its room.
const KEPT: Duration = Duration::from_mins(5);

/// The searches in the repository of one folder, by their text.
#[derive(Debug, Default)]
pub struct Searches(HashMap<String, Search>);

#[derive(Debug, Default)]
struct Search {
    is_running: bool,
    /// With the time of the answer.
    found: Option<(Duration, Vec<Found>)>,
}

/// What there is to see of a search.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look<'a> {
    /// Something new can still come.
    pub is_running: bool,
    /// Empty as long as nothing is known.
    pub found: &'a [Found],
}

impl Searches {
    /// True if the daemon has to be asked, whose answer goes to [`Searches::answered`]. `now` is any
    /// clock that never goes back.
    pub fn want(&mut self, text: &str, now: Duration) -> bool {
        let age = |at: Duration| now.saturating_sub(at);
        self.0.retain(|_, search| {
            let is_kept = search.found.as_ref().is_some_and(|(at, _)| age(*at) < KEPT);
            search.is_running || is_kept
        });
        let search = self.0.entry(text.trim().to_owned()).or_default();
        let is_fresh = search
            .found
            .as_ref()
            .is_some_and(|(at, _)| age(*at) < FRESH);
        let has_to_ask = !search.is_running && !is_fresh;
        search.is_running |= has_to_ask;
        has_to_ask
    }

    /// `None` if the daemon did not answer. What was known before still counts then.
    pub fn answered(&mut self, text: &str, found: Option<Vec<Found>>, now: Duration) {
        let search = self.0.entry(text.trim().to_owned()).or_default();
        search.is_running = false;
        if let Some(found) = found {
            search.found = Some((now, found));
        }
    }

    pub fn look(&self, text: &str) -> Look<'_> {
        let Some(search) = self.0.get(text.trim()) else {
            return Look::default();
        };
        let found = search.found.as_ref();
        Look {
            is_running: search.is_running,
            found: found.map_or(&[], |(_, found)| found),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn a_text_is_asked_for_once_while_its_answer_is_new() {
        let mut searches = Searches::default();
        assert!(searches.want(" 7", at(0)));
        assert!(searches.look("7 ").is_running);
        assert!(!searches.want("7", at(1)));
        searches.answered("7", Some(vec![]), at(2));
        assert!(!searches.look("7").is_running);
        assert!(!searches.want("7", at(31)));
        assert!(searches.want("7", at(32)));
    }

    #[test]
    fn a_search_that_failed_is_asked_for_again() {
        let mut searches = Searches::default();
        assert!(searches.want("", at(0)));
        searches.answered("", None, at(1));
        assert_eq!(searches.look(""), Look::default());
        assert!(searches.want("", at(1)));
    }
}
