//! Notices that the pull request of a folder was merged.

use std::collections::HashMap;

use super::PullRequest;

/// The addresses of the pull requests that were seen open, by folder. One that was merged before anybody saw it says
/// nothing about the work in the folder.
#[derive(Debug, Default)]
pub struct Merges(HashMap<String, String>);

impl Merges {
    /// `now` is the pull request of the branch that is checked out in `folder`. Returns whether it was merged since it
    /// was seen open. That stays so until there is another one.
    pub fn see(&mut self, folder: &str, now: Option<&PullRequest>) -> bool {
        match now {
            Some(now) if now.is_merged => {
                let was_open = self.is_waiting(folder, &now.url);
                if !was_open {
                    self.forget(folder);
                }
                was_open
            }
            Some(now) if now.is_open() => {
                self.0.insert(folder.to_owned(), now.url.clone());
                false
            }
            _ => {
                self.forget(folder);
                false
            }
        }
    }

    /// Whether the pull request at `url` is still the last one that was seen open there.
    pub fn is_waiting(&self, folder: &str, url: &str) -> bool {
        self.0.get(folder).is_some_and(|open| open == url)
    }

    pub fn forget(&mut self, folder: &str) {
        self.0.remove(folder);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::pull_request;
    use super::*;

    #[test]
    fn only_a_pull_request_that_was_open_can_be_merged_now() {
        let mut merges = Merges::default();
        let mut see = |request: Option<(u64, &str)>| {
            let request = request.map(|(number, state)| pull_request(number, state));
            merges.see("/work", request.as_ref())
        };
        assert!(!see(Some((1, "merged"))));
        assert!(!see(Some((1, "open"))));
        assert!(see(Some((1, "merged"))));
        assert!(
            see(Some((1, "merged"))),
            "it may not have been possible before"
        );
        assert!(!see(Some((2, "merged"))), "another one");
        assert!(!see(Some((1, "merged"))));

        assert!(!see(Some((1, "open"))));
        assert!(!see(Some((1, "closed"))));
        assert!(!see(Some((1, "merged"))));

        assert!(!see(Some((1, "open"))));
        assert!(!see(None));
        assert!(!see(Some((1, "merged"))));
    }
}
