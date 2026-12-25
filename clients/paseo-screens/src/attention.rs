//! When the user has seen that an agent is done.

/// It counts as seen when the user comes to its chat, but not when it ends while they are there.
#[derive(Debug, Default)]
pub(crate) struct Attention {
    /// The agent whose chat is in front of the user.
    seen: Option<String>,
    /// They just came to it.
    is_new: bool,
    /// They marked it as unread, and have done nothing in it since.
    is_away: bool,
}

impl Attention {
    /// Whether to tell the daemon. `is_ready` once it and the client agree on what is in the chat.
    pub(crate) fn follow(&mut self, seen: Option<&str>, is_ready: bool, is_wanted: bool) -> bool {
        if self.seen.as_deref() != seen {
            self.seen = seen.map(Into::into);
            self.is_new = seen.is_some();
            self.is_away = false;
        }
        if self.is_away {
            return false;
        }
        let came = is_ready && std::mem::take(&mut self.is_new);
        came && is_wanted
    }

    /// The user wants to see it again later, though it is in front of them.
    pub(crate) fn look_away(&mut self) {
        self.is_away = true;
    }

    /// That did not work.
    pub(crate) fn undo_look_away(&mut self) {
        self.is_away = false;
    }

    /// The user turns to what is in front of them, as if they came to it.
    pub(crate) fn look_back(&mut self) {
        if std::mem::take(&mut self.is_away) {
            self.is_new = true;
        }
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
    fn what_is_marked_unread_waits_until_the_user_turns_to_it() {
        let mut attention = Attention::default();
        attention.follow(Some("a"), true, false);
        attention.look_away();
        assert!(!attention.follow(Some("a"), true, true));
        attention.look_back();
        assert!(attention.follow(Some("a"), true, true));

        attention.look_away();
        attention.undo_look_away();
        assert!(!attention.follow(Some("a"), true, true), "nothing happened");

        attention.look_away();
        assert!(!attention.follow(Some("b"), true, false));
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
