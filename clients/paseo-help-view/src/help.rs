//! The menu for help in the footer of a wide sidebar, and the sheet of a phone that has it on a page.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, SharedString, Window, px};
use paseo_ui::button::{Place, icon_button};
use paseo_ui::control::{Press, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::footer::{self, FooterAction, Rest};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Entry, Fact, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::{
    SIDEBAR_ADD_PROJECT, SIDEBAR_FOOTER_OVERFLOW, SIDEBAR_HELP, SIDEBAR_MORE, SIDEBAR_SCHEDULES,
    SIDEBAR_USAGE_ICON,
};
use paseo_ui::pointer::{Pointer, sizing};
use paseo_ui::theme::{ActiveTheme, icon};

use crate::names;

const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
const NEWS: &str = "https://paseo.sh/changelog";
const COMMUNITY: &str = "https://discord.gg/jz8T2uahpH";
/// Issues about this app are not Paseo's. Only the version is filled in.
pub(crate) const ISSUE: &str = concat!(
    "https://github.com/kentwaitfor/paseo-rust-gpui/issues/new?template=bug.yml&system=",
    env!("CARGO_PKG_VERSION")
);
/// Of the icons in a phone's menu that go with its text.
const TOUCH_ICON: gpui::Pixels = px(18.);

/// What the user chose that others have to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Shortcuts,
    Diagnostics,
    Usage,
    Archived,
    Schedules,
    AddProject,
    Hosts,
    Settings,
}

impl Wish {
    /// The help is a menu of its own.
    fn of(action: FooterAction) -> Option<Self> {
        Some(match action {
            FooterAction::AddProject => Wish::AddProject,
            FooterAction::Usage => Wish::Usage,
            FooterAction::Hosts => Wish::Hosts,
            FooterAction::Schedules => Wish::Schedules,
            FooterAction::Archived => Wish::Archived,
            FooterAction::Settings => Wish::Settings,
            FooterAction::Help => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Wish(Wish),
    /// Opens a page in the browser.
    Page(&'static str),
}

/// What is known of the version of a daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Version {
    /// It is not connected.
    Offline,
    /// It didn't say its version.
    Unknown,
    Known(String),
}

impl Version {
    fn text(&self) -> SharedString {
        match self {
            Self::Offline => "Offline".into(),
            Self::Unknown => "\u{2014}".into(),
            Self::Known(version) => match version.trim() {
                "" => "\u{2014}".into(),
                version if version.starts_with('v') => version.to_owned().into(),
                version => format!("v{version}").into(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostVersion {
    pub id: String,
    pub label: SharedString,
    pub version: Version,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Footer,
    /// With what finds no room in the footer.
    FullFooter,
    Phone,
}

/// The button, with its menu.
pub struct HelpButton {
    spot: Spot,
    menu: Entity<Menu<Choice>>,
    hosts: Vec<HostVersion>,
    /// Whether the sidebar shows it already.
    has_usage: bool,
    /// What finds no room in the footer.
    rest: Vec<FooterAction>,
}

impl EventEmitter<Wish> for HelpButton {}

impl HelpButton {
    /// For the footer of a wide sidebar.
    pub fn in_footer(cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| {
            Menu::new(names::HELP_MENU, Opens::AboveAtEnd, cx)
                .distance(px(8.))
                .width(px(280.))
        });
        Self::new(Spot::Footer, menu, cx)
    }

    /// For a footer that has too little room for all of its buttons.
    pub fn in_full_footer(cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| {
            Menu::new(names::REST_MENU, Opens::AboveAtEnd, cx)
                .distance(px(8.))
                .width(px(240.))
        });
        Self::new(Spot::FullFooter, menu, cx)
    }

    /// For the bar of a phone's sidebar, together with what else has no button there.
    pub fn on_phone(cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| {
            let menu = Menu::new(names::MORE_MENU, Opens::Above, cx);
            menu.sheet_on_phones(Some("More".into()))
        });
        Self::new(Spot::Phone, menu, cx)
    }

    fn new(spot: Spot, menu: Entity<Menu<Choice>>, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&menu, |_, _, event, cx| match event {
            MenuEvent::Chosen(Choice::Wish(wish)) => cx.emit(*wish),
            MenuEvent::Chosen(Choice::Page(page)) => cx.open_url(page),
            // The button looks different while it is open.
            MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
        })
        .detach();
        let button = Self {
            spot,
            menu,
            hosts: Vec::new(),
            has_usage: true,
            rest: Vec::new(),
        };
        button.fill(cx);
        button
    }

    /// The versions below the menu, in this order.
    pub fn show_hosts(&mut self, hosts: Vec<HostVersion>, cx: &mut Context<Self>) {
        if self.hosts != hosts {
            self.hosts = hosts;
            self.fill(cx);
        }
    }

    /// What finds no room in the footer now.
    pub fn show_rest(&mut self, rest: &[FooterAction], cx: &mut Context<Self>) {
        if self.rest != rest {
            self.rest = rest.to_vec();
            self.fill(cx);
        }
    }

    /// As the sidebar wants it. It keeps the button.
    pub fn rest_of_footer(own: &Entity<Self>) -> Rest {
        let button = own.clone();
        Rest {
            button: own.clone().into(),
            show: Rc::new(move |rest, cx| button.update(cx, |own, cx| own.show_rest(rest, cx))),
        }
    }

    /// The sheet has the usage only if the sidebar has not.
    pub fn show_usage(&mut self, has_usage: bool, cx: &mut Context<Self>) {
        if self.has_usage != has_usage {
            self.has_usage = has_usage;
            self.fill(cx);
        }
    }

    fn fill(&self, cx: &mut Context<Self>) {
        let entries = match self.spot {
            Spot::Footer => self.help(cx),
            Spot::FullFooter => self.rest(cx),
            Spot::Phone => self.more(cx),
        };
        self.menu.update(cx, |menu, cx| menu.show(entries, cx));
    }

    fn help(&self, cx: &App) -> Vec<Entry<Choice>> {
        let item = |name, label: &'static str, icon, choice| {
            Item::new(name, label, choice).icon_of(icon, icon::SM)
        };
        // Where people use a finger, there is no keyboard for them.
        let shortcuts = (!Pointer::of(cx).is_finger()).then(|| {
            let choice = Choice::Wish(Wish::Shortcuts);
            item(
                names::SHORTCUTS,
                "Keyboard shortcuts",
                Icon::Keyboard,
                choice,
            )
            .into()
        });
        let own = Fact {
            name: names::APP_VERSION,
            label: "Paseo".into(),
            value: VERSION.into(),
        };
        let hosts = self.hosts.iter().map(|host| Fact {
            name: names::host_version(&host.id),
            label: host.label.clone(),
            value: host.version.text(),
        });
        [Entry::Label("Help".into())]
            .into_iter()
            .chain(shortcuts)
            .chain([
                item(
                    names::WHATS_NEW,
                    "What's new",
                    Icon::Gift,
                    Choice::Page(NEWS),
                )
                .into(),
                item(
                    names::RUN_DIAGNOSTICS,
                    "Run diagnostics",
                    Icon::Activity,
                    Choice::Wish(Wish::Diagnostics),
                )
                .into(),
                Entry::Separator,
                Entry::Label("Report an issue".into()),
                item(
                    names::DISCORD,
                    "Discord",
                    Icon::Discord,
                    Choice::Page(COMMUNITY),
                )
                .into(),
                item(
                    names::ISSUE,
                    "Create GitHub issue",
                    Icon::GitHub,
                    Choice::Page(ISSUE),
                )
                .into(),
                Entry::Separator,
                Entry::Facts([own].into_iter().chain(hosts).collect()),
            ])
            .collect()
    }

    fn rest(&self, cx: &App) -> Vec<Entry<Choice>> {
        let item = |action: &FooterAction| {
            let (name, label) = (action.name(), action.label());
            let item = match Wish::of(*action) {
                Some(wish) => Item::new(name, label, Choice::Wish(wish)),
                None => Item::submenu(name, label, self.help(cx)),
            };
            let item = item.icon_of(action.icon(), icon::SM);
            let item = match action.shortcut() {
                Some(shortcut) => item.shortcut(shortcut),
                None => item,
            };
            Entry::from(item)
        };
        self.rest.iter().map(item).collect()
    }

    fn more(&self, cx: &App) -> Vec<Entry<Choice>> {
        let item = |name, label: &'static str, icon, wish| {
            let item = Item::new(name, label, Choice::Wish(wish)).icon_of(icon, TOUCH_ICON);
            Entry::from(item)
        };
        let usage = (!self.has_usage).then(|| {
            let usage = item(SIDEBAR_USAGE_ICON, "Usage", Icon::CircleGauge, Wish::Usage);
            [usage, Entry::Separator]
        });
        let help = Item::submenu(SIDEBAR_HELP, "Help and support", self.help(cx));
        usage
            .into_iter()
            .flatten()
            .chain([
                item(names::ARCHIVED, "Archived", Icon::Archive, Wish::Archived),
                item(
                    SIDEBAR_SCHEDULES,
                    "Schedules",
                    Icon::CalendarClock,
                    Wish::Schedules,
                ),
                Entry::Separator,
                item(
                    SIDEBAR_ADD_PROJECT,
                    "Add project",
                    Icon::FolderPlus,
                    Wish::AddProject,
                ),
                help.icon_of(Icon::CircleQuestionMark, TOUCH_ICON).into(),
            ])
            .collect()
    }
}

impl Render for HelpButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let is_open = self.menu.read(cx).is_open();
        let button = match self.spot {
            Spot::Footer | Spot::FullFooter => {
                let muted = theme.colors.foreground_muted;
                let (name, label, icon) = match self.spot {
                    Spot::FullFooter => (SIDEBAR_FOOTER_OVERFLOW, footer::MORE, Icon::ChevronUp),
                    _ => (SIDEBAR_HELP, "Help and support", Icon::CircleQuestionMark),
                };
                let named = (name, label);
                let sizing = sizing(window, cx);
                let button = icon_button(named, icon, muted, Place::Footer, sizing, theme);
                let button = button.highlighted(is_open, theme);
                if is_open {
                    button
                } else {
                    button.tooltip(Tooltip::new(label, Side::Top))
                }
            }
            Spot::Phone => {
                let named = (SIDEBAR_MORE, "More");
                let color = theme.colors.foreground;
                let place = Place::Capsule;
                icon_button(named, Icon::Ellipsis, color, place, Sizing::Touch, theme)
            }
        };
        let menu = self.menu.clone();
        let press: Press = Box::new(move |_, window, cx| {
            menu.update(cx, |menu, cx| menu.toggle(window, cx));
        });
        button.on_click(press).child(self.menu.clone())
    }
}
