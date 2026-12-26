//! The menu for what the list shows, and how: "Display preferences".
//!
//! Its first page has one item for each decision, with what is chosen now. The options are one page
//! further.

use gpui::prelude::*;
use gpui::{App, Entity, Pixels, px};
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Entry, Item, Menu, Opens};
use paseo_ui::names::Name;
use paseo_ui::project_tile::initial_of_last;
use paseo_ui::theme::Theme;
use paseo_workspaces::{
    Arrange, Arrangement, Catalog, ChecksDisplay, Choices, Grouping, Labelled, RowItem, Show,
    Shown, Sort, TitleSource, Trailing,
};

use crate::hosts::Hosts;
use crate::view::ListEvent;
use crate::{labels, names};

const WIDTH: Pixels = px(232.);
const ICON: Pixels = px(14.);
/// Its circle is as large as the dots of the labels then.
const HOLLOW_DOT: Pixels = px(11.);

/// What is chosen now, except for the filter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Display {
    grouping: Grouping,
    /// `None` if the grouping leaves no choice.
    sort: Option<Sort>,
    shows_background: bool,
    pub(crate) shown: Shown,
}

impl Display {
    pub fn new(arrangement: &Arrangement, shown: &Shown) -> Self {
        Self {
            grouping: arrangement.grouping(),
            sort: arrangement.shown_sort(),
            shows_background: arrangement.shows_background,
            shown: shown.clone(),
        }
    }
}

pub(crate) fn new(cx: &mut App) -> Entity<Menu<ListEvent>> {
    cx.new(|cx| {
        Menu::new(names::DISPLAY, Opens::BelowAtEnd, cx)
            .width(WIDTH)
            .sheet_on_phones(Some("Display".into()))
    })
}

pub(crate) fn entries(
    own: &Display,
    choices: &Choices,
    hosts: &Hosts,
    catalog: &Catalog,
    theme: &Theme,
) -> Vec<Entry<ListEvent>> {
    let groupings = Grouping::ALL.map(|grouping| {
        let (label, icon) = grouping_label(grouping);
        let name = names::grouping(grouping.word());
        let item = Item::new(name, label, Arrange::Group(grouping).into());
        let item = item.icon_of(icon, ICON);
        item.chosen(grouping == own.grouping).into()
    });
    let titles = TitleSource::ALL.map(|title| {
        let (label, icon) = title_label(title);
        let name = names::title_source(title.word());
        let item = Item::new(name, label, Show::Title(title).into());
        let item = item.icon_of(icon, ICON);
        item.chosen(title == own.shown.title).into()
    });
    let grouping = Item::submenu(names::DISPLAY_GROUPING, "Grouping", groupings.into());
    let title = Item::submenu(names::DISPLAY_TITLE, "Title", titles.into());
    let mut entries = vec![grouping.value(grouping_label(own.grouping).0).into()];
    entries.extend(own.sort.map(|sort| self::sort(own, sort, choices)));
    entries.push(title.value(title_label(own.shown.title).0).into());
    entries.push(Item::submenu(names::DISPLAY_SHOW, "Show", show(&own.shown)).into());

    // Both make the same list shorter, so they stand together.
    let mut line = Some(Entry::Separator);
    if choices.hosts.len() > 1 {
        let is_active = !choices.filter.hosts.is_empty();
        let all = Item::submenu(names::DISPLAY_HOSTS, "Host", self::hosts(choices, hosts));
        entries.extend(line.take());
        entries.push(all.dot(is_active).into());
    }
    // One project is the whole list.
    if choices.projects.len() > 1 {
        let is_active = !choices.filter.projects.is_empty();
        let all = Item::submenu(names::DISPLAY_PROJECTS, "Project", projects(choices));
        entries.extend(line);
        entries.push(all.dot(is_active).into());
    }
    let is_active = !choices.filter.labels.is_empty();
    // A filter can go on hiding something while nobody can tell the labels.
    if is_active || !catalog.choices().is_empty() {
        let all = labels(choices, catalog, theme);
        let all = Item::submenu(names::DISPLAY_LABELS, "Labels", all);
        entries.extend([Entry::Separator, all.dot(is_active).into()]);
    }
    let background = Item::new(
        names::DISPLAY_BACKGROUND,
        "Show background",
        Arrange::Background.into(),
    );
    let background = background.chosen(own.shows_background).stays_open();
    entries.extend([Entry::Separator, background.into()]);
    entries
}

const fn grouping_label(grouping: Grouping) -> (&'static str, Icon) {
    match grouping {
        Grouping::Project => ("Project", Icon::Folder),
        Grouping::State => ("Status", Icon::CircleDashed),
        Grouping::None => ("None", Icon::List),
    }
}

const fn title_label(title: TitleSource) -> (&'static str, Icon) {
    match title {
        TitleSource::Title => ("Title", Icon::Type),
        TitleSource::Branch => ("Branch name", Icon::GitBranch),
    }
}

const fn sort_label(sort: Sort) -> &'static str {
    match sort {
        Sort::Manual => "Manual",
        Sort::Created => "Created",
        Sort::LastPrompt => "Last prompt",
        Sort::State => "Status",
        Sort::StateChange => "Status change",
    }
}

fn sort(own: &Display, chosen: Sort, choices: &Choices) -> Entry<ListEvent> {
    let is_possible = |sort: Sort| choices.has_times || !sort.needs_times();
    let mut entries: Vec<Entry<ListEvent>> = vec![];
    let mut is_told = false;
    for sort in Sort::offered(own.grouping) {
        let choose = Arrange::Sort(*sort).into();
        if is_possible(*sort) {
            let item = Item::new(names::sort(sort.word()), sort_label(*sort), choose);
            entries.push(item.chosen(*sort == chosen).into());
        } else if !std::mem::replace(&mut is_told, true) {
            let text = "Update hosts to sort workspaces";
            let item = Item::new(names::DISPLAY_OLD_DAEMON, text, choose);
            entries.push(item.disabled(true).into());
        }
    }
    let item = Item::submenu(names::DISPLAY_SORT, "Sort", entries);
    match is_possible(chosen) {
        true => item.value(sort_label(chosen)).into(),
        false => item.into(),
    }
}

fn show(shown: &Shown) -> Vec<Entry<ListEvent>> {
    let items = RowItem::ALL.map(|own| {
        let (label, icon) = match own {
            RowItem::Branch => ("Branch", Icon::GitBranch),
            RowItem::Project => ("Project", Icon::Folder),
            RowItem::Host => ("Host", Icon::Server),
            RowItem::Change => ("Pull request", Icon::GitPullRequest),
            RowItem::Service => ("Services", Icon::Globe),
            RowItem::Labels => ("Labels", Icon::Tag),
            RowItem::Waiting => ("Waiting count", Icon::Hourglass),
            RowItem::Heartbeats => ("Heartbeats", Icon::HeartPulse),
        };
        let name = names::row_item(own.word());
        option(name, label, icon, Show::Item(own), shown.items.has(own))
    });
    let checks = ChecksDisplay::ALL.map(|own| {
        let (label, icon) = match own {
            ChecksDisplay::IconAndText => ("Icon and text", Icon::Captions),
            ChecksDisplay::Icon => ("Icon only", Icon::CircleCheck),
            ChecksDisplay::None => ("Hidden", Icon::EyeOff),
        };
        let name = names::checks_display(own.word());
        let item = Item::new(name, label, Show::Checks(own).into());
        item.icon_of(icon, ICON).chosen(own == shown.checks).into()
    });
    let checks = Item::submenu(names::DISPLAY_CHECKS, "Checks", checks.into());
    let trailing = [
        (Trailing::Diff, "diff", "Diff stats", Icon::Diff),
        (Trailing::Time, "timestamp", "Last activity", Icon::Clock),
    ];
    let trailing = trailing.map(|(own, word, label, icon)| {
        let name = names::trailing(word);
        option(
            name,
            label,
            icon,
            Show::Trailing(own),
            shown.trailing == own,
        )
    });
    let checks = checks.icon_of(Icon::CircleCheck, ICON).into();
    let mut entries = Vec::from(items);
    entries.extend([checks, Entry::Separator]);
    entries.extend(trailing);
    entries
}

/// One of several that can be on together.
fn option(
    name: Name,
    label: &'static str,
    icon: Icon,
    choice: Show,
    is_on: bool,
) -> Entry<ListEvent> {
    let item = Item::new(name, label, choice.into());
    item.icon_of(icon, ICON).chosen(is_on).stays_open().into()
}

fn hosts(choices: &Choices, hosts: &Hosts) -> Vec<Entry<ListEvent>> {
    let chosen = &choices.filter.hosts;
    let all = Item::new(names::ALL_HOSTS, "All hosts", Arrange::AllHosts.into());
    let all = all.chosen(chosen.is_empty()).stays_open();
    let each = choices.hosts.iter().map(|(id, name)| {
        let choose = Arrange::Host(id.clone()).into();
        let item = Item::new(names::host_choice(id), name.clone(), choose);
        let item = match hosts.get(id) {
            Some(own) => item.host(own.machine, own.reach),
            None => item.room_for_icon(),
        };
        item.chosen(chosen.contains(id)).stays_open().into()
    });
    [all.into()].into_iter().chain(each).collect()
}

fn projects(choices: &Choices) -> Vec<Entry<ListEvent>> {
    let chosen = &choices.filter.projects;
    let all = Item::new(
        names::ALL_PROJECTS,
        "All projects",
        Arrange::AllProjects.into(),
    );
    let all = all.chosen(chosen.is_empty()).stays_open();
    let each = choices.projects.iter().map(|(key, name)| {
        let choose = Arrange::Project(key.clone()).into();
        let item = Item::new(names::project_choice(key), name.clone(), choose);
        let item = item.project(&key.0, initial_of_last(name));
        item.chosen(chosen.contains(key)).stays_open().into()
    });
    [all.into()].into_iter().chain(each).collect()
}

fn labels(choices: &Choices, catalog: &Catalog, theme: &Theme) -> Vec<Entry<ListEvent>> {
    let chosen = &choices.filter.labels;
    let own = catalog.choices().into_iter().map(|label| {
        let name = label.name.as_str();
        let choice = Labelled::With(label.name.key());
        let is_chosen = chosen.contains(&choice);
        let choose = Arrange::Label(choice).into();
        let item = Item::new(names::label_filter(name), name.to_owned(), choose);
        let item = item.colored(labels::ink(label.color, theme));
        item.chosen(is_chosen).stays_open().into()
    });
    let mut entries: Vec<Entry<ListEvent>> = own.collect();
    let choose = Arrange::Label(Labelled::Not).into();
    let unlabelled = Item::new(names::UNLABELLED, "Unlabelled", choose);
    let unlabelled = unlabelled.icon_of(Icon::Circle, HOLLOW_DOT);
    let is_chosen = chosen.contains(&Labelled::Not);
    entries.push(unlabelled.chosen(is_chosen).stays_open().into());
    if !chosen.is_empty() {
        let clear = Item::new(
            names::CLEAR_LABELS,
            "Clear filter",
            Arrange::AnyLabel.into(),
        );
        entries.extend([Entry::Separator, clear.stays_open().into()]);
    }
    let manage = Item::new(
        names::MANAGE_LABELS,
        "Manage labels…",
        ListEvent::ManageLabels,
    );
    entries.extend([Entry::Separator, manage.into()]);
    entries
}
