//! What a new workspace starts with.

/// The user chooses one of these.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Target {
    /// An agent, whose chat is to see.
    #[default]
    Chat,
    /// A terminal with the user's shell.
    Shell,
    /// A terminal with the profile that has this ID.
    Profile(String),
}

impl Target {
    /// What there is of it. The daemon can lose a profile, and then it is the chat.
    #[must_use]
    pub fn there(self, has_profile: impl FnOnce(&str) -> bool) -> Self {
        match self {
            Self::Profile(id) if !has_profile(&id) => Self::Chat,
            target => target,
        }
    }

    pub const fn is_terminal(&self) -> bool {
        !matches!(self, Self::Chat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_that_is_gone_becomes_the_chat() {
        let there = |target: Target| target.there(|id| id == "a");
        let profile = |id: &str| Target::Profile(id.into());
        assert_eq!(there(profile("a")), profile("a"));
        assert_eq!(there(profile("b")), Target::Chat);
        assert_eq!(there(Target::Shell), Target::Shell);
        assert_eq!(there(Target::Chat), Target::Chat);
    }
}
