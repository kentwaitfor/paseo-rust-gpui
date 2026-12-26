//! What a person can do with a link in a text, after a right click or when a finger rests on it.

use gpui::{Context, SharedString};

use crate::file_actions::{OpenFileAction, OpenFileOffers};
use crate::icon::Icon;
use crate::menu::{Entry, Item, Menu, Opens};
use crate::names::Name;
use crate::theme::icon::SM;

pub const LINK_MENU: Name = Name::new("markdown-link-menu");
pub const OPEN_IN_PASEO: Name = Name::new("markdown-link-menu-open-in-paseo");
pub const OPEN: Name = Name::new("markdown-link-menu-open");
pub const OPEN_TO_SIDE: Name = Name::new("markdown-link-menu-open-to-side");
pub const COPY: Name = Name::new("markdown-link-menu-copy");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkAction {
    /// A web page, in a tab.
    OpenInTab,
    /// As a click does.
    Open,
    OpenToSide,
    Copy,
    File(OpenFileAction),
}

/// What it leads to, and so what is in the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkGoal {
    Web {
        opens_in_tab: bool,
    },
    /// Another program opens it.
    Program,
    /// Something in Paseo itself.
    Paseo,
    File {
        offers: OpenFileOffers,
        has_side: bool,
    },
    Folder(OpenFileOffers),
}

/// A narrow window shows `title` over it, which is where the link leads.
pub fn link_menu(
    title: SharedString,
    goal: &LinkGoal,
    cx: &mut Context<Menu<LinkAction>>,
) -> Menu<LinkAction> {
    let mut menu = Menu::new(LINK_MENU, Opens::Below, cx).sheet_on_phones(Some(title));
    menu.show(goal.entries(), cx);
    menu
}

impl LinkGoal {
    pub fn entries(&self) -> Vec<Entry<LinkAction>> {
        use LinkAction as A;
        let item = |name, label: &'static str, action, icon| {
            Entry::from(Item::new(name, label, action).icon_of(icon, SM))
        };
        let copy = || item(COPY, "Copy link", A::Copy, Icon::Copy);
        let open_in_paseo = |action| item(OPEN_IN_PASEO, "Open in Paseo", action, Icon::Globe);
        match self {
            Self::Web { opens_in_tab } => {
                let tab = opens_in_tab.then(|| open_in_paseo(A::OpenInTab));
                let label = "Open in default browser";
                let open = item(OPEN, label, A::Open, Icon::ExternalLink);
                tab.into_iter().chain([open, copy()]).collect()
            }
            Self::Program => {
                let label = "Open in external app";
                vec![item(OPEN, label, A::Open, Icon::ExternalLink), copy()]
            }
            Self::Paseo => vec![open_in_paseo(A::Open), copy()],
            Self::File { offers, has_side } => {
                let mut entries = vec![item(OPEN, "Open file", A::Open, Icon::FileText)];
                if *has_side {
                    let label = "Open to the side";
                    let icon = Icon::ArrowRightToLine;
                    entries.push(item(OPEN_TO_SIDE, label, A::OpenToSide, icon));
                }
                entries.push(Entry::Separator);
                entries.extend(of_file(offers));
                entries
            }
            Self::Folder(offers) => of_file(offers),
        }
    }
}

fn of_file(offers: &OpenFileOffers) -> Vec<Entry<LinkAction>> {
    offers.entries_among(&LINK_MENU, LinkAction::File)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(goal: &LinkGoal) -> Vec<Option<LinkAction>> {
        let said = |entry| match entry {
            Entry::Item(item) => Item::action(&item).copied(),
            _ => None,
        };
        goal.entries().into_iter().map(said).collect()
    }

    #[test]
    fn each_goal_has_what_fits() {
        use LinkAction::{Copy, File, Open, OpenInTab, OpenToSide};
        let web = |opens_in_tab| said(&LinkGoal::Web { opens_in_tab });
        assert_eq!(web(true), [Some(OpenInTab), Some(Open), Some(Copy)]);
        assert_eq!(web(false), [Some(Open), Some(Copy)]);
        assert_eq!(said(&LinkGoal::Program), [Some(Open), Some(Copy)]);
        assert_eq!(said(&LinkGoal::Paseo), [Some(Open), Some(Copy)]);
        let offers = OpenFileOffers::default();
        let copy_path = Some(File(OpenFileAction::CopyPath));
        assert_eq!(said(&LinkGoal::Folder(offers.clone())), [copy_path]);
        let has_side = true;
        let file = LinkGoal::File { offers, has_side };
        assert_eq!(said(&file), [Some(Open), Some(OpenToSide), None, copy_path]);
    }
}
