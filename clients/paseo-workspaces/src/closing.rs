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

    /// What the user has to agree to before it. `losses` tells of each tab that closes.
    pub fn question(self, losses: &[Loss]) -> Option<Question> {
        let title = match self {
            Self::Itself => return losses.first().and_then(|loss| loss.question()),
            Self::Left => "Close tabs to the left?",
            Self::Right => "Close tabs to the right?",
            Self::Others => "Close other tabs?",
        };
        let count =
            |is_meant: fn(&Loss) -> bool| losses.iter().filter(|loss| is_meant(loss)).count();
        let agents = count(|loss| matches!(loss, Loss::Agent { .. }));
        let terminals = count(|loss| matches!(loss, Loss::Terminal));
        let unsaved = count(|loss| matches!(loss, Loss::Changes));
        let tabs = losses.len() - agents - terminals;
        let mut text = match (agents, terminals, tabs) {
            (0, 0, 0) => return None,
            (_, 0, 0) => format!("This will archive {agents} agent(s)."),
            (0, _, 0) => format!("This will close {terminals} terminal(s)."),
            (0, 0, _) => format!("This will close {tabs} tab(s)."),
            (_, _, 0) => {
                format!("This will archive {agents} agent(s) and close {terminals} terminal(s).")
            }
            (_, 0, _) => format!("This will archive {agents} agent(s) and close {tabs} tab(s)."),
            (0, _, _) => {
                format!("This will close {terminals} terminal(s) and close {tabs} tab(s).")
            }
            (_, _, _) => format!(
                "This will archive {agents} agent(s), close {terminals} terminal(s), and close \
                 {tabs} tab(s)."
            ),
        };
        if terminals > 0 {
            text += " Any running process in a closed terminal will be stopped immediately.";
        }
        if unsaved > 0 {
            text += &format!(
                "\n\n{unsaved} tab(s) have unsaved changes. Closing will discard those drafts."
            );
        }
        let yes = "Close";
        Some(Question { title, text, yes })
    }
}

/// What the user loses when a tab closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loss {
    /// Only the tab goes. What it shows stays as it is.
    Nothing,
    /// What the user wrote there and did not save or send.
    Changes,
    /// The terminal ends, with what runs in it.
    Terminal,
    /// The agent is archived.
    Agent { is_running: bool },
}

impl Loss {
    /// Before the tab closes by itself.
    fn question(self) -> Option<Question> {
        let (title, text, yes) = match self {
            Self::Nothing | Self::Agent { is_running: false } => return None,
            Self::Changes => (
                "Unsaved changes",
                "This tab has changes that have not been saved. Closing it will discard the draft.",
                "Close without saving",
            ),
            Self::Terminal => (
                "Close terminal?",
                "Any running process in this terminal will be stopped immediately.",
                "Close",
            ),
            Self::Agent { is_running: true } => (
                "Archive running agent?",
                "This agent is still running. Archiving it will stop the agent and close the tab.",
                "Archive",
            ),
        };
        let text = text.into();
        Some(Question { title, text, yes })
    }
}

/// What the user is asked. The other answer is always "Cancel".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub title: &'static str,
    pub text: String,
    pub yes: &'static str,
}

/// Whether they can close together. False if there are none, or if one of them can't be closed
/// here yet.
pub fn can_close(tabs: &[&Subject]) -> bool {
    let can_close = |tab: &&Subject| match tab {
        Subject::Terminal(_) | Subject::Subagent(_) | Subject::Draft(_) => true,
        Subject::Agent(_) => false,
    };
    !tabs.is_empty() && tabs.iter().all(can_close)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_are_meant_from_where_the_user_points() {
        let row = ["a", "b", "c", "d"].map(|id| Subject::Terminal(id.into()));
        let meant = |closing: Closing| {
            let tabs = closing.of(&row, &row[1]);
            assert!(can_close(&tabs));
            let id = |tab: &&Subject| match tab {
                Subject::Terminal(id) | Subject::Agent(id) | Subject::Draft(id) => id.clone(),
                Subject::Subagent(key) => key.id.clone(),
            };
            tabs.iter().map(id).collect::<String>()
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
        assert!(!can_close(&Closing::Left.of(&row, &row[1])));
        assert!(!can_close(&[]));
    }

    /// The texts are those of the original.
    #[test]
    fn the_user_is_asked_before_something_is_lost() {
        let title = |loss: Loss| Some(Closing::Itself.question(&[loss])?.title);
        assert_eq!(title(Loss::Nothing), None);
        assert_eq!(title(Loss::Agent { is_running: false }), None);
        let running = Loss::Agent { is_running: true };
        assert_eq!(title(running), Some("Archive running agent?"));
        assert_eq!(title(Loss::Terminal), Some("Close terminal?"));
        assert_eq!(title(Loss::Changes), Some("Unsaved changes"));
    }

    #[test]
    fn one_question_covers_all_that_close_together() {
        let text = |losses: &[Loss]| Closing::Others.question(losses).unwrap().text;
        let agent = Loss::Agent { is_running: true };
        let (terminal, tab) = (Loss::Terminal, Loss::Nothing);
        let stops = "Any running process in a closed terminal will be stopped immediately.";
        assert_eq!(Closing::Others.question(&[]), None);
        assert_eq!(text(&[agent]), "This will archive 1 agent(s).");
        // Even if nothing is lost.
        assert_eq!(text(&[tab, tab]), "This will close 2 tab(s).");
        assert_eq!(
            text(&[terminal]),
            format!("This will close 1 terminal(s). {stops}")
        );
        assert_eq!(
            text(&[agent, terminal]),
            format!("This will archive 1 agent(s) and close 1 terminal(s). {stops}")
        );
        assert_eq!(
            text(&[agent, tab]),
            "This will archive 1 agent(s) and close 1 tab(s)."
        );
        assert_eq!(
            text(&[terminal, tab]),
            format!("This will close 1 terminal(s) and close 1 tab(s). {stops}")
        );
        assert_eq!(
            text(&[agent, terminal, tab, Loss::Changes]),
            format!(
                "This will archive 1 agent(s), close 1 terminal(s), and close 2 tab(s). {stops}\n\n\
                 1 tab(s) have unsaved changes. Closing will discard those drafts."
            )
        );
    }
}
