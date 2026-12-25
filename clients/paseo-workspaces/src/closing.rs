//! Which tabs close together, and what the user has to know before they do.

use crate::tabs::Subject;

/// Which tabs the user wants to close, seen from one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closing {
    Itself,
    Left,
    Right,
    Others,
}

impl Closing {
    /// Those that it means of a row, which is read from left to right.
    pub fn of<'a>(
        self,
        row: impl IntoIterator<Item = &'a Subject>,
        subject: &Subject,
    ) -> Vec<&'a Subject> {
        let row: Vec<_> = row.into_iter().collect();
        let Some(own) = row.iter().position(|tab| *tab == subject) else {
            return Vec::new();
        };
        let is_meant = |at: usize| match self {
            Self::Itself => at == own,
            Self::Left => at < own,
            Self::Right => at > own,
            Self::Others => at != own,
        };
        let tabs = row.into_iter().enumerate();
        tabs.filter_map(|(at, tab)| is_meant(at).then_some(tab))
            .collect()
    }

    /// The question before it, for this many terminals.
    pub fn question(self, terminals: usize) -> (&'static str, String) {
        let title = match self {
            Self::Itself => "Close terminal?",
            Self::Left => "Close tabs to the left?",
            Self::Right => "Close tabs to the right?",
            Self::Others => "Close other tabs?",
        };
        let text = match self {
            Self::Itself => {
                "Any running process in this terminal will be stopped immediately.".into()
            }
            Self::Left | Self::Right | Self::Others => format!(
                "This will close {terminals} terminal(s). Any running process in a closed \
                 terminal will be stopped immediately."
            ),
        };
        (title, text)
    }
}

/// The terminals among `tabs`. `None` if there is anything that can't be closed yet, or nothing.
pub fn closable(tabs: &[&Subject]) -> Option<Vec<String>> {
    let terminal = |tab: &&Subject| match tab {
        Subject::Terminal(id) => Some(id.clone()),
        Subject::Agent(_) => None,
    };
    let terminals: Option<Vec<_>> = tabs.iter().map(terminal).collect();
    terminals.filter(|terminals| !terminals.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_are_meant_from_where_the_user_points() {
        let row = ["a", "b", "c", "d"].map(|id| Subject::Terminal(id.into()));
        let meant = |closing: Closing| {
            let tabs = closing.of(&row, &row[1]);
            closable(&tabs).unwrap_or_default().concat()
        };
        assert_eq!(meant(Closing::Itself), "b");
        assert_eq!(meant(Closing::Left), "a");
        assert_eq!(meant(Closing::Right), "cd");
        assert_eq!(meant(Closing::Others), "acd");
        assert!(Closing::Left.of(&row, &row[0]).is_empty());
        let gone = Subject::Terminal("gone".into());
        assert!(Closing::Others.of(&row, &gone).is_empty());
    }

    #[test]
    fn an_agent_does_not_close_yet() {
        let row = [Subject::Agent("a".into()), Subject::Terminal("t".into())];
        assert_eq!(closable(&Closing::Left.of(&row, &row[1])), None);
        assert_eq!(closable(&[]), None);
    }
}
