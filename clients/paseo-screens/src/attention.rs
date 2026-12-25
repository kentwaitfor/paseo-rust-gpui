//! When the user has seen that an agent is done.

/// It counts as seen when the user comes to its chat, but not when it ends while they are there.
#[derive(Debug, Default)]
pub(crate) struct Attention {
    /// The agent whose chat is in front of the user.
    seen: Option<String>,
    /// They just came to it.
    is_new: bool,
}

impl Attention {
    /// Whether to tell the daemon. `is_ready` once it and the client agree on what is in the chat.
    pub(crate) fn follow(&mut self, seen: Option<&str>, is_ready: bool, is_wanted: bool) -> bool {
        if self.seen.as_deref() != seen {
            self.seen = seen.map(Into::into);
            self.is_new = seen.is_some();
        }
        let came = is_ready && std::mem::take(&mut self.is_new);
        came && is_wanted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_seen_once_when_the_user_comes() {
        let mut attention = Attention::default();
        assert!(!attention.follow(Some("a"), false, true), "not ready");
        assert!(attention.follow(Some("a"), true, true));
        assert!(!attention.follow(Some("a"), true, true), "said already");
        assert!(!attention.follow(None, true, false));
        assert!(attention.follow(Some("a"), true, true), "came back");
    }

    #[test]
    fn what_ends_in_front_of_the_user_stays() {
        let mut attention = Attention::default();
        assert!(!attention.follow(Some("a"), true, false));
        assert!(!attention.follow(Some("a"), true, true));
        assert!(attention.follow(Some("b"), true, true));
    }
}
