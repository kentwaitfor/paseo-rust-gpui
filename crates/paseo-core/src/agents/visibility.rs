//! Who sees an agent in a list.

/// Whom an agent works for, which decides where it shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Visibility {
    #[default]
    Shown,
    /// Reports to whoever started it. It never asks the user for attention.
    Background,
    /// Works for the daemon itself, so only its exact id finds it.
    Internal,
}

/// How much of what goes on in the background a list has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reach {
    #[default]
    Nothing,
    /// Usual agents in background workspaces, for clients that do not know background agents.
    Workspaces,
    Everything,
}

impl Reach {
    /// Whether a list has an agent, which can be in a background workspace.
    pub fn has(self, agent: Visibility, in_background_workspace: bool) -> bool {
        match agent {
            Visibility::Internal => false,
            Visibility::Background => self == Self::Everything,
            Visibility::Shown => !in_background_workspace || self != Self::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_clients_never_get_a_background_agent() {
        use Reach::{Everything, Nothing, Workspaces};
        use Visibility::{Background, Internal, Shown};
        let has = |agent, place| [Nothing, Workspaces, Everything].map(|r| r.has(agent, place));
        assert_eq!(has(Shown, false), [true; 3]);
        assert_eq!(has(Shown, true), [false, true, true]);
        assert_eq!(has(Background, false), [false, false, true]);
        assert_eq!(has(Internal, false), [false; 3]);
    }
}
