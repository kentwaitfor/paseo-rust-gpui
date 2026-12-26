//! What the button for a new tab offers.

use gpui::{Pixels, SharedString};
use jiff::Zoned;
use paseo_shortcuts::Action;
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Entry, Item};
use paseo_ui::theme::icon;
use paseo_workspaces::{Dock, Launch, Subject, Surroundings};

use crate::archived::{Archived, submenu};
use crate::names;
use crate::tabs::TabsEvent;

/// What a new tab can be about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewTab {
    Launch(Launch),
    /// A terminal with what the profile with this ID starts.
    Profile(String),
}

/// What there is in the workspace for new tabs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewTabs {
    pub around: Surroundings,
    pub profiles: Vec<TerminalProfile>,
    /// Another terminal is still being made.
    pub is_making_terminal: bool,
    /// The agents of the workspace that were archived. `None` if the daemon can't list them.
    pub archived: Option<Archived>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalProfile {
    pub id: String,
    pub name: String,
    pub icon: Option<Icon>,
}

/// How a list of what a new tab can become shows it, with the keys for it.
pub fn look_of(launch: Launch) -> (&'static str, Icon, Option<Action>) {
    match launch {
        Launch::Agent => ("Agent", Icon::SquarePen, Some(Action::NewAgent)),
        Launch::Terminal => ("Terminal", Icon::SquareTerminal, Some(Action::NewTerminal)),
        Launch::Changes => ("Changes", Icon::FileDiff, None),
        Launch::Diff => ("Diff", Icon::FileDiff, Some(Action::ShowChanges)),
        Launch::Files => ("Files", Icon::Files, Some(Action::ShowFiles)),
        Launch::Browser => ("Browser", Icon::Globe, Some(Action::NewBrowser)),
        Launch::PullRequest => ("Pull request", Icon::GitPullRequest, None),
    }
}

/// A list of all files or changes is not offered where one is already.
fn is_there<'a>(launch: Launch, mut tabs: impl Iterator<Item = &'a Subject>) -> bool {
    match launch {
        Launch::Changes => tabs.any(|tab| *tab == Subject::CHANGES_TREE),
        Launch::Files => tabs.any(|tab| *tab == Subject::FILES),
        _ => false,
    }
}

/// With its icon if it has one. Its name starts at the same place without one.
pub(crate) fn room_for_profile<A>(
    item: Item<A>,
    profile: &TerminalProfile,
    size: Pixels,
) -> Item<A> {
    match profile.icon {
        Some(own) => item.icon_of(own, size),
        None => item.room_for_icon(),
    }
}

/// `tabs` are those beside the new one.
pub(crate) fn new_tabs<'a>(
    dock: Dock,
    tabs: impl Iterator<Item = &'a Subject> + Clone,
    can_reopen: bool,
    new: &NewTabs,
    now: &Zoned,
) -> Vec<Entry<TabsEvent>> {
    let launches = Launch::offered(dock, new.around).into_iter();
    let launches = launches.filter(|launch| !is_there(*launch, tabs.clone()));
    let mut entries: Vec<Entry<TabsEvent>> = launches
        .map(|launch| {
            let (label, icon, action) = look_of(launch);
            let event = TabsEvent::New(NewTab::Launch(launch));
            let item = Item::new(names::new_tab(launch), label, event).icon_of(icon, icon::SM);
            let item = match action {
                Some(action) => item.shortcut(action),
                None => item,
            };
            let is_busy = launch == Launch::Terminal && new.is_making_terminal;
            item.disabled(is_busy).into()
        })
        .collect();
    if dock == Dock::Main {
        let label = "Reopen closed tab";
        let reopen = Item::new(names::REOPEN_CLOSED, label, TabsEvent::Reopen);
        let reopen = reopen
            .icon_of(Icon::RotateCcw, icon::SM)
            .shortcut(Action::ReopenTab);
        entries.extend([Entry::Separator, reopen.disabled(!can_reopen).into()]);
        let archived = new.archived.as_ref();
        let archived = archived.map(|archived| submenu(archived, now, TabsEvent::Archived));
        entries.extend(archived.map(Entry::from));
    }
    if new.profiles.is_empty() {
        return entries;
    }
    entries.extend([Entry::Separator, Entry::Label("Terminal profiles".into())]);
    entries.extend(new.profiles.iter().map(|profile| {
        let event = TabsEvent::New(NewTab::Profile(profile.id.clone()));
        let name = names::terminal_profile(&profile.id);
        let label = SharedString::from(profile.name.clone());
        let item = Item::new(name, label, event).disabled(new.is_making_terminal);
        room_for_profile(item, profile, icon::SM).into()
    }));
    let edit = Item::new(
        names::EDIT_PROFILES,
        "Edit profiles",
        TabsEvent::EditProfiles,
    );
    entries.extend([Entry::Separator, edit.into()]);
    entries
}
