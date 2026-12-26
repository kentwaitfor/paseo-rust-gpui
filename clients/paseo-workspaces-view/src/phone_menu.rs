//! What the menu in the header has besides the usual in a narrow window, where there is no room for
//! the scripts' button and no button for new tabs.

use gpui::App;
use paseo_shortcuts::Action;
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Entry, Item};
use paseo_ui::theme::{ActiveTheme, icon};
use paseo_workspaces::{Script, Side, Stage, Tone};

use crate::header::{Does, HeaderEvent};
use crate::names;
use crate::new_tab_menu::{NewTab, TerminalProfile, room_for_profile};
use crate::panes::PaneOffers;
use crate::scripts::{Scripts, ScriptsEvent, color, ending};
use crate::tabs::TabsEvent;

/// What there is to do in a narrow window only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhoneOffers {
    pub is_in_focus_mode: bool,
    /// Of the only pane that is to see. `None` where a pane can't be split.
    pub pane: Option<PaneOffers>,
    /// Whether a tab was closed that can come back.
    pub reopens: bool,
    /// Whether the workspace can be archived now.
    pub archives: bool,
    pub profiles: Vec<TerminalProfile>,
    /// Another terminal is still being made.
    pub is_making_terminal: bool,
}

/// Above what a wide window has, too.
pub(crate) fn above(offers: &PhoneOffers, scripts: &Scripts, cx: &App) -> Vec<Entry<Does>> {
    let item = |name, label, event| Item::new(name, label, Does::Tabs(event));
    let exit = offers.is_in_focus_mode.then(|| {
        let event = TabsEvent::ExitFocusMode;
        item(names::HEADER_EXIT_FOCUS, "Exit focus mode", event)
    });
    let splits = offers.pane.filter(|pane| pane.splits).map(|_| {
        [
            (names::HEADER_SPLIT_RIGHT, "Split pane right", Side::Right),
            (names::HEADER_SPLIT_DOWN, "Split pane down", Side::Below),
        ]
        .map(|(name, label, side)| item(name, label, TabsEvent::Split(side)))
    });
    let maximized = offers.pane.and_then(|pane| pane.is_maximized);
    let maximize = maximized.map(|is_maximized| {
        let label = match is_maximized {
            true => "Restore pane",
            false => "Maximize pane",
        };
        let event = Does::Header(HeaderEvent::ToggleMaximized);
        Item::new(names::HEADER_MAXIMIZE, label, event)
    });
    let scripts = (!scripts.all.is_empty()).then(|| all_scripts(scripts, cx));
    let items = exit.into_iter().chain(splits.into_iter().flatten());
    let items = items.chain(maximize).chain(scripts);
    items.map(Entry::from).collect()
}

pub(crate) fn reopen(offers: &PhoneOffers) -> Item<Does> {
    let event = Does::Tabs(TabsEvent::Reopen);
    Item::new(names::HEADER_REOPEN, "Reopen closed tab", event)
        .icon(Icon::RotateCcw)
        .shortcut(Action::ReopenTab)
        .disabled(!offers.reopens)
}

/// Below what a wide window has, too.
pub(crate) fn below(offers: &PhoneOffers) -> Vec<Entry<Does>> {
    let archive = Does::Header(HeaderEvent::Archive);
    let archive = Item::new(names::HEADER_ARCHIVE, "Archive workspace", archive)
        .icon(Icon::Archive)
        .disabled(!offers.archives);
    let mut entries = vec![
        Entry::Separator,
        archive.into(),
        Entry::Separator,
        Entry::Label("Terminal profiles".into()),
    ];
    entries.extend(offers.profiles.iter().map(|profile| {
        let event = TabsEvent::New(NewTab::Profile(profile.id.clone()));
        let name = names::header_profile(&profile.id);
        let item = Item::new(name, profile.name.clone(), Does::Tabs(event));
        let item = item.disabled(offers.is_making_terminal);
        room_for_profile(item, profile, icon::MD).into()
    }));
    let edit = Does::Tabs(TabsEvent::EditProfiles);
    let edit = Item::new(names::HEADER_EDIT_PROFILES, "Edit profiles", edit);
    entries.extend([Entry::Separator, edit.into()]);
    entries
}

fn all_scripts(scripts: &Scripts, cx: &App) -> Item<Does> {
    let rows = scripts.all.iter();
    let rows = rows.map(|script| one_script(script, scripts, cx).into());
    let running = scripts.all.iter().filter(|script| script.is_running());
    let running: Vec<_> = running.map(|script| script.name.clone()).collect();
    let color = color(Tone::of_all(&scripts.all), cx.theme());
    let item = Item::submenu(names::HEADER_SCRIPTS, "Scripts", rows.collect());
    let item = item.colored_icon(Icon::Play, icon::MD, color);
    match &running[..] {
        [] => item,
        [only] => item.value(only.clone()),
        [..] => item.value(format!("{} running", running.len())),
    }
}

/// A script that runs has a page of its own. A press starts any other.
fn one_script(script: &Script, scripts: &Scripts, cx: &App) -> Item<Does> {
    let theme = cx.theme();
    let name = names::script_row(&script.name);
    let kind = match script.is_service {
        true => Icon::Globe,
        false => Icon::SquareTerminal,
    };
    let item = match &script.stage {
        Stage::Running { .. } => {
            Item::submenu(name, script.name.clone(), of_running(script, scripts)).value("Running")
        }
        Stage::Stopped { exit_code } => {
            let start = || Does::Script(ScriptsEvent::Start(script.name.clone()));
            let tagged = |item: Item<Does>| match exit_code {
                Some(code) => {
                    let (text, color) = ending(*code, theme);
                    item.tag(text, color)
                }
                None => item,
            };
            // It may have stopped while its page was open.
            let run = Item::new(names::script_action(&script.name, "run"), "Run", start())
                .icon(Icon::Play)
                .disabled(scripts.is_starting);
            tagged(Item::new(name, script.name.clone(), start()))
                .icon_at_end(Icon::Play)
                .disabled(scripts.is_starting)
                .left_open(vec![tagged(run).into()])
        }
    };
    item.colored_icon(kind, icon::MD, color(script.tone(), theme))
}

fn of_running(script: &Script, scripts: &Scripts) -> Vec<Entry<Does>> {
    let Stage::Running { terminal, link, .. } = &script.stage else {
        return vec![];
    };
    let item = |action, label: &'static str, icon, event| {
        let name = names::script_action(&script.name, action);
        Item::new(name, label, Does::Script(event)).icon(icon)
    };
    let open = link.as_ref().map(|link| {
        let event = ScriptsEvent::Open(link.clone());
        item("open", "View service", Icon::Eye, event)
    });
    let view = terminal.as_ref().map(|terminal| {
        let event = ScriptsEvent::View(terminal.clone());
        item("view", "View terminal", Icon::SquareTerminal, event)
    });
    let copy = link.as_ref().map(|link| {
        let event = ScriptsEvent::Copy(link.clone());
        item("copy", "Copy URL", Icon::Copy, event).description(link.label.clone())
    });
    let restart = ScriptsEvent::Restart(script.name.clone());
    let restart = item("restart", "Restart", Icon::RotateCw, restart);
    let stop = ScriptsEvent::Stop(script.name.clone());
    // What comes of it is to see on this page.
    let stop = item("stop", "Stop", Icon::Square, stop).stays_open();
    let last = [restart, stop].map(|item| item.disabled(scripts.is_stopping));
    let all = open.into_iter().chain(view).chain(copy).chain(last);
    all.map(Entry::from).collect()
}
