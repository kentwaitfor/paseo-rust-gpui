//! The agents of a workspace that were archived, as a menu in another one.

use gpui::SharedString;
use jiff::{Timestamp, Zoned};
use paseo_ui::ago::short;
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Entry, Item};

use crate::names;

/// How many are to see. Another place shows them all.
pub const MOST_ARCHIVED: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedAgent {
    pub id: String,
    pub title: Option<SharedString>,
    /// Of its provider.
    pub icon: Icon,
    pub archived_at: Timestamp,
}

impl ArchivedAgent {
    pub fn label(&self) -> SharedString {
        let title = self.title.clone().filter(|title| !title.is_empty());
        title.unwrap_or_else(|| "New session".into())
    }
}

/// What a daemon that lists them has told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Archived {
    Loading,
    /// Why there is no list.
    Failed(SharedString),
    /// The last one first.
    Agents(Vec<ArchivedAgent>),
}

/// What the user wants to see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchivedEvent {
    /// The agent with this ID. It stays archived.
    Open(String),
    All,
}

/// Leads to them from a menu with the actions `A`.
pub(crate) fn submenu<A>(archived: &Archived, now: &Zoned, act: fn(ArchivedEvent) -> A) -> Item<A> {
    let entries = match archived {
        Archived::Loading => vec![Entry::Hint("Loading...".into(), None)],
        Archived::Failed(reason) => {
            let text = format!("Could not load archived agents: {reason}");
            vec![Entry::Hint(text.into(), None)]
        }
        Archived::Agents(agents) if agents.is_empty() => {
            vec![Entry::Hint("No archived agents".into(), None)]
        }
        Archived::Agents(agents) => {
            let item = |agent: &ArchivedAgent| {
                let name = names::archived_agent(&agent.id);
                let open = act(ArchivedEvent::Open(agent.id.clone()));
                let item = Item::new(name, agent.label(), open).icon(agent.icon);
                item.hint(short(agent.archived_at, now).0).into()
            };
            let all = Item::new(names::ALL_ARCHIVED, "Show all", act(ArchivedEvent::All));
            let agents = agents.iter().take(MOST_ARCHIVED).map(item);
            agents.chain([Entry::Separator, all.into()]).collect()
        }
    };
    Item::submenu(names::ARCHIVED_AGENTS, "Archived agents", entries).icon(Icon::ArchiveRestore)
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::*;

    #[test]
    fn it_says_why_there_are_none() {
        let now = Timestamp::UNIX_EPOCH.to_zoned(TimeZone::UTC);
        for (archived, text) in [
            (Archived::Loading, "Loading..."),
            (Archived::Agents(vec![]), "No archived agents"),
            (
                Archived::Failed("No answer".into()),
                "Could not load archived agents: No answer",
            ),
        ] {
            let hint = Entry::Hint(text.into(), None);
            let wanted = Item::submenu(names::ARCHIVED_AGENTS, "Archived agents", vec![hint]);
            let own = submenu(&archived, &now, |event| event);
            assert_eq!(own, wanted.icon(Icon::ArchiveRestore));
        }
    }
}
