//! The row with the tabs of an open workspace.
//!
//! In a narrow window the original has a list in the header in its place.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, MouseButton, MouseDownEvent,
    Pixels, Role, ScrollHandle, SharedString, Subscription, Window, container_query, div,
    linear_color_stop, linear_gradient, px,
};
use jiff::Zoned;
use paseo_content::links::{full_path, relative_path};
use paseo_shortcuts::Action;
use paseo_ui::button::{Place, icon_button};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Details, Press, Ring, Tooltip};
use paseo_ui::file_icon::FileIcon;
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Header, Sizing};
use paseo_ui::loader::spinner_of;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::header_in;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_workspaces::worktree_setup::Status;
use paseo_workspaces::{Closing, Subject, Tab, row_scrolls, tab_widths};

use crate::ago::{ago, in_words};
use crate::explorer::loading;
use crate::mark::{self, Backdrop};
use crate::names;

/// With the line below it.
const HEIGHT: Pixels = px(36.);
/// The place of the buttons for a new tab and for another pane, which is still to come.
const FOR_BUTTONS: f32 = 36. + 27.;
/// Of the button for another pane, with the space before it.
const OTHER_PANE: Pixels = px(1. + 20.);
/// How much of a tab the cross and the fade before it take.
const OVER_TITLE: Pixels = px(48.);
/// The part of that in which the title fades.
const FADE: f32 = 0.55;
/// What a title gets beyond what its letters need.
pub(crate) const SPARE: f32 = 4.;
const UNSAVED: Pixels = px(8.);
/// What the dot takes, with the space before it.
const FOR_UNSAVED: f32 = 8. + 4.;
const DELAY: Duration = Duration::from_millis(400);
/// Of what a tab tells while a mouse rests on it.
const DETAILS: Pixels = px(720.);

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabsEvent {
    Select(Subject),
    New(NewTab),
    /// The one that closed last comes back.
    Reopen,
    /// The user has not confirmed it yet.
    Close(Closing, Subject),
    CopyId(Subject),
    /// Show the file at this full path in its folder, in the program of this device for that.
    Reveal(String),
    /// Open the file at this full path in the program that this device has for it.
    OpenByDefault(String),
    Download(String),
    /// Go to this file of the workspace in the tree of all files.
    ShowInFiles(String),
    /// The full path of a file.
    CopyPath(String),
    /// Its path in the workspace.
    CopyRelativePath(String),
    Rename(Subject),
    /// The command that goes on with this agent's chat in a terminal.
    CopyResumeCommand(String),
    /// Let the daemon load this agent again.
    Reload(String),
}

/// What a new tab can be about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewTab {
    Agent,
    /// With the user's shell.
    Terminal,
    /// With what the profile with this ID starts.
    Profile(String),
}

/// What this device does with files of the workspace. Nothing, if the daemon is on another one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NearFiles {
    /// The program that shows files in their folders.
    pub file_manager: Option<SharedString>,
    pub opens_by_default: bool,
}

/// What the menu for new tabs offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewTabs {
    pub profiles: Vec<TerminalProfile>,
    /// Another terminal is still being made.
    pub is_making_terminal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalProfile {
    pub id: String,
    pub name: String,
    pub icon: Option<Icon>,
}

pub struct TabsView {
    tabs: Vec<Tab>,
    /// Of the workspace.
    folder: Option<String>,
    near: NearFiles,
    /// Those that close, or would if the user says yes.
    closing: BTreeSet<Subject>,
    scroll: ScrollHandle,
    clock: Rc<dyn Fn(&App) -> Zoned>,
    new_tab: Entity<Menu<TabsEvent>>,
    can_reopen: bool,
    new: NewTabs,
    /// Of the tab that had the last right click.
    of_tab: Option<(Entity<Menu<TabsEvent>>, Subscription)>,
    /// It looks as if the mouse were on it since its menu opened, until the mouse leaves it.
    lit: Option<Subject>,
    _new_tab: Subscription,
}

impl EventEmitter<TabsEvent> for TabsView {}

/// What the button for a new tab offers.
fn new_tabs(can_reopen: bool, new: &NewTabs) -> Vec<Entry<TabsEvent>> {
    let item = |name: Name, label: &'static str, icon: Icon, event: TabsEvent| {
        Item::new(name, label, event).icon_of(icon, icon::SM)
    };
    let agent = TabsEvent::New(NewTab::Agent);
    let agent = item(names::NEW_AGENT, "Agent", Icon::SquarePen, agent).shortcut(Action::NewAgent);
    let terminal = TabsEvent::New(NewTab::Terminal);
    let terminal = item(
        names::NEW_TERMINAL,
        "Terminal",
        Icon::SquareTerminal,
        terminal,
    );
    let terminal = terminal.shortcut(Action::NewTerminal);
    let (label, event) = ("Reopen closed tab", TabsEvent::Reopen);
    let reopen = item(names::REOPEN_CLOSED, label, Icon::RotateCcw, event);
    let mut entries = vec![
        agent.into(),
        terminal.disabled(new.is_making_terminal).into(),
        Entry::Separator,
        reopen
            .shortcut(Action::ReopenTab)
            .disabled(!can_reopen)
            .into(),
    ];
    if !new.profiles.is_empty() {
        entries.extend([Entry::Separator, Entry::Label("Terminal profiles".into())]);
    }
    entries.extend(new.profiles.iter().map(|profile| {
        let event = TabsEvent::New(NewTab::Profile(profile.id.clone()));
        let name = names::terminal_profile(&profile.id);
        let item = Item::new(name, profile.name.clone(), event).disabled(new.is_making_terminal);
        let item = match profile.icon {
            Some(own) => item.icon_of(own, icon::SM),
            None => item.room_for_icon(),
        };
        item.into()
    }));
    entries
}

impl TabsView {
    /// `clock` tells the time where the user is.
    pub fn new(clock: impl Fn(&App) -> Zoned + 'static, cx: &mut Context<Self>) -> Self {
        let new_tab = cx.new(|cx| {
            let mut menu = Menu::new(names::NEW_TAB_MENU, Opens::Below, cx).least_width(px(200.));
            menu.show(new_tabs(false, &NewTabs::default()), cx);
            menu
        });
        Self {
            _new_tab: cx.subscribe(&new_tab, Self::hear_menu),
            new_tab,
            can_reopen: false,
            new: NewTabs::default(),
            of_tab: None,
            lit: None,
            tabs: vec![],
            folder: None,
            near: NearFiles::default(),
            closing: BTreeSet::new(),
            scroll: ScrollHandle::new(),
            clock: Rc::new(clock),
        }
    }

    pub fn show(&mut self, tabs: Vec<Tab>, cx: &mut Context<Self>) {
        if self.tabs == tabs {
            return;
        }
        let selected = |tabs: &[Tab]| tabs.iter().position(|tab| tab.is_selected);
        let subject = |tabs: &[Tab]| selected(tabs).map(|at| tabs[at].subject.clone());
        if subject(&self.tabs) != subject(&tabs)
            && let Some(at) = selected(&tabs)
        {
            self.scroll.scroll_to_item(at);
        }
        self.tabs = tabs;
        cx.notify();
    }

    /// Whether there is a tab to bring back.
    pub fn can_reopen(&mut self, can_reopen: bool, cx: &mut Context<Self>) {
        if self.can_reopen != can_reopen {
            self.can_reopen = can_reopen;
            self.show_new_tabs(cx);
        }
    }

    pub fn offer(&mut self, new: NewTabs, cx: &mut Context<Self>) {
        if self.new != new {
            self.new = new;
            self.show_new_tabs(cx);
        }
    }

    fn show_new_tabs(&self, cx: &mut Context<Self>) {
        let entries = new_tabs(self.can_reopen, &self.new);
        self.new_tab.update(cx, |menu, cx| menu.show(entries, cx));
    }

    /// Where the workspace is, if that is known.
    pub fn set_near_files(&mut self, near: NearFiles) {
        self.near = near;
    }

    pub fn set_folder(&mut self, folder: Option<String>) {
        self.folder = folder;
    }

    /// These have a spinner in place of their cross.
    pub fn close_soon(&mut self, closing: BTreeSet<Subject>, cx: &mut Context<Self>) {
        if self.closing != closing {
            self.closing = closing;
            cx.notify();
        }
    }

    fn hear_menu(
        &mut self,
        _: Entity<Menu<TabsEvent>>,
        event: &MenuEvent<TabsEvent>,
        cx: &mut Context<Self>,
    ) {
        match event {
            MenuEvent::Chosen(event) => {
                if matches!(event, TabsEvent::Rename(_)) {
                    self.lit = None;
                    cx.notify();
                }
                cx.emit(event.clone());
            }
            // Its button changes.
            MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
        }
    }

    fn open_menu(
        &mut self,
        subject: &Subject,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entries = self.entries_of(subject);
        let menu = cx.new(|cx| {
            let menu = Menu::new(names::tab_menu(subject), Opens::Below, cx);
            let mut menu = menu.least_width(px(220.));
            menu.show(entries, cx);
            menu
        });
        menu.update(cx, |menu, cx| menu.open_at(event.position, window, cx));
        let events = cx.subscribe(&menu, Self::hear_menu);
        self.of_tab = Some((menu, events));
        self.lit = Some(subject.clone());
        cx.notify();
    }

    fn left(&mut self, subject: &Subject, cx: &mut Context<Self>) {
        // The menu lies over the tab, but belongs to it.
        let has_menu = (self.of_tab.as_ref()).is_some_and(|(menu, _)| menu.read(cx).is_open());
        if !has_menu && self.lit.as_ref() == Some(subject) {
            self.lit = None;
            cx.notify();
        }
    }

    fn entries_of(&self, subject: &Subject) -> Vec<Entry<TabsEvent>> {
        let item = |name: &str, label: &'static str, icon: Icon, event: TabsEvent| {
            Item::new(names::tab_menu_item(subject, name), label, event).icon_of(icon, icon::MD)
        };
        let row = self.tabs.iter().map(|tab| &tab.subject);
        let close = |name: &str, label: &'static str, icon: Icon, closing: Closing| {
            let has_any = !closing.of(row.clone(), subject).is_empty();
            let event = TabsEvent::Close(closing, subject.clone());
            Entry::from(item(name, label, icon, event).disabled(!has_any))
        };
        let copy = |name: &str, label: &'static str, id: &str| {
            let start: String = id.chars().take(7).collect();
            let event = TabsEvent::CopyId(subject.clone());
            item(name, label, Icon::Copy, event).hint(start).into()
        };
        let rename = || {
            let event = TabsEvent::Rename(subject.clone());
            item("rename", "Rename", Icon::Pencil, event).into()
        };
        let mut entries = match subject {
            Subject::Draft(_) => vec![],
            Subject::Agent(id) => {
                let resume = TabsEvent::CopyResumeCommand(id.clone());
                let label = "Copy resume command";
                vec![
                    item("copy-resume-command", label, Icon::Copy, resume).into(),
                    copy("copy-agent-id", "Copy agent id", id),
                    rename(),
                ]
            }
            Subject::Terminal(id) => {
                vec![copy("copy-terminal-id", "Copy terminal id", id), rename()]
            }
            Subject::Subagent(_) => vec![],
            Subject::File(path) => self.entries_of_file(subject, path),
            Subject::Changes | Subject::Commit(_) | Subject::Setup(_) => vec![],
        };
        if !entries.is_empty() {
            entries.push(Entry::Separator);
        }
        entries.extend([
            close(
                "close-left",
                "Close to the left",
                Icon::ArrowLeftToLine,
                Closing::Left,
            ),
            close(
                "close-right",
                "Close to the right",
                Icon::ArrowRightToLine,
                Closing::Right,
            ),
            close(
                "close-others",
                "Close other tabs",
                Icon::CopyX,
                Closing::Others,
            ),
        ]);
        if let Subject::Agent(id) = subject {
            let event = TabsEvent::Reload(id.clone());
            let reload = item("reload-agent", "Reload agent", Icon::RotateCw, event);
            let why = "Reload agent to update skills, MCPs or login status.";
            entries.push(reload.tooltip(why).into());
        }
        entries.push(close("close", "Close", Icon::X, Closing::Itself));
        entries
    }

    fn entries_of_file(&self, subject: &Subject, path: &str) -> Vec<Entry<TabsEvent>> {
        let folder = self.folder.as_deref().unwrap_or_default();
        let item = |name: &str, label: SharedString, icon: Icon, event: TabsEvent| {
            let name = names::tab_menu_item(subject, name);
            Entry::from(Item::new(name, label, event).icon_of(icon, icon::SM))
        };
        let (whole, relative) = (full_path(path, folder), relative_path(path, folder));
        let in_tree = relative.clone().map(|path| {
            let event = TabsEvent::ShowInFiles(path);
            item(
                "reveal-in-files",
                "Reveal in Files".into(),
                Icon::FolderTree,
                event,
            )
        });
        let reveal = self.near.file_manager.as_ref().map(|program| {
            let label = format!("Reveal in {program}").into();
            let event = TabsEvent::Reveal(whole.clone());
            item("reveal-in-file-manager", label, Icon::FolderOpen, event)
        });
        let by_default = self.near.opens_by_default.then(|| {
            let event = TabsEvent::OpenByDefault(whole.clone());
            let label = "Open in default app".into();
            item("open-in-default-app", label, Icon::AppWindow, event)
        });
        let download = TabsEvent::Download(path.to_owned());
        let download = item("download", "Download".into(), Icon::Download, download);
        let copy = TabsEvent::CopyPath(whole.clone());
        let copy = item("copy-path", "Copy path".into(), Icon::Copy, copy);
        let copy_relative = relative.map(|path| {
            let event = TabsEvent::CopyRelativePath(path);
            item(
                "copy-relative-path",
                "Copy relative path".into(),
                Icon::Copy,
                event,
            )
        });
        let before = [in_tree, reveal, by_default].into_iter().flatten();
        before
            .chain([download, copy])
            .chain(copy_relative)
            .collect()
    }

    fn on_press(event: TabsEvent, cx: &Context<Self>) -> Press {
        let view = cx.weak_entity();
        Box::new(move |_, _, cx| {
            // It is there, because somebody pressed something in it.
            let _ = view.update(cx, |_, cx| cx.emit(event.clone()));
        })
    }

    /// The cross, and before it the title that fades into the tab.
    fn draw_cross(&self, tab: &Tab, group: SharedString, cx: &Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let filled = match tab.is_selected {
            true => colors.surface_selected,
            false => colors.surface_hover,
        };
        let is_closing = self.closing.contains(&tab.subject);
        let is_lit = self.lit.as_ref() == Some(&tab.subject);
        let name = names::close_tab(&tab.subject);
        let own = SharedString::from(name.as_str().to_owned());
        let foreground = colors.foreground;
        let glyph = if is_closing {
            let name = Name::of(name.as_str(), "spinner");
            spinner_of(name, px(12.), colors.foreground_muted).into_any_element()
        } else {
            Icon::X
                .draw(px(12.), Sizing::Pointer)
                .text_color(colors.foreground_muted)
                .group_hover(own.clone(), move |cross| cross.text_color(foreground))
                .into_any_element()
        };
        let cross = div()
            .group(own)
            .named(name.clone())
            .role(Role::Button)
            .aria_label("Close")
            .size(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::SM)
            .child(glyph);
        let cross = Control::new(name, cross, Ring::Around(radius::SM));
        let close = TabsEvent::Close(Closing::Itself, tab.subject.clone());
        let press = Self::on_press(close, cx);
        let cross = cross.on_click(Box::new(move |event, window, cx| {
            cx.stop_propagation();
            if !is_closing {
                press(event, window, cx);
            }
        }));
        div()
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .w(OVER_TITLE)
            .pr_1()
            .flex()
            .items_center()
            .justify_end()
            .rounded_r(radius::MD)
            .bg(linear_gradient(
                90.,
                linear_color_stop(Color::alpha(filled, 0.), 0.),
                linear_color_stop(filled, FADE),
            ))
            .when(
                !is_closing && !is_lit && !Pointer::of(cx).is_finger(),
                |cross| cross.invisible().group_hover(group, Styled::visible),
            )
            .child(
                div()
                    // Otherwise the tab would be pressed as well.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(cross),
            )
    }

    fn draw_new_tab(&self, size: Pixels, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let menu = self.new_tab.clone();
        let named = (names::NEW_TAB, "New tab");
        let color = theme.colors.foreground_extra_muted;
        let button = icon_button(
            named,
            Icon::Plus,
            color,
            Place::Block,
            Sizing::Pointer,
            theme,
        )
        .tooltip(Tooltip::new("New tab", Side::Bottom).small())
        .size(size)
        .when(menu.read(cx).is_open(), |button| {
            button.bg(theme.colors.interaction_highlight)
        });
        let toggle = menu.clone();
        div()
            .relative()
            .child(button.on_click(Box::new(move |_, window, cx| {
                toggle.update(cx, |menu, cx| menu.toggle(window, cx));
            })))
            .child(menu)
    }

    fn draw(&self, room: Pixels, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let titles = self.tabs.iter().map(|tab| {
            let letters = text_width(title(tab), theme.font_sizes.base, window);
            let dot = if tab.is_unsaved { FOR_UNSAVED } else { 0. };
            // A browser tells the width in whole points, the nearest ones.
            f32::from(letters.round()) + SPARE + dot
        });
        let room = f32::from(room) - FOR_BUTTONS;
        let is_scrolling = row_scrolls(room, self.tabs.len());
        let widths = tab_widths(room, &titles.collect::<Vec<_>>());
        let now = (self.clock)(cx);
        let tabs = self.tabs.iter().zip(widths).map(|(tab, width)| {
            let is_lit = self.lit.as_ref() == Some(&tab.subject);
            let button = draw_tab(tab, is_lit, px(width), &now, window, theme);
            let group = SharedString::from(names::tab(&tab.subject).as_str().to_owned());
            let (menu, close) = (tab.subject.clone(), tab.subject.clone());
            let left = tab.subject.clone();
            let button = button.on_click(Self::on_press(TabsEvent::Select(menu.clone()), cx));
            let cross = self.draw_cross(tab, group.clone(), cx);
            div()
                .named(Name::of(group.as_ref(), "frame"))
                .group(group)
                .relative()
                .flex_none()
                // Half of the space between two of them.
                .mx(px(2.))
                .on_hover(cx.listener(move |view, is_there, _, cx| {
                    if !is_there {
                        view.left(&left, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |view, event, window, cx| {
                        view.open_menu(&menu, event, window, cx);
                    }),
                )
                .on_aux_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                    if event.is_middle_click() {
                        cx.emit(TabsEvent::Close(Closing::Itself, close.clone()));
                    }
                }))
                .child(button)
                .child(cross)
        });
        let inline = (!is_scrolling).then(|| {
            div()
                .flex_none()
                .px_1()
                .child(self.draw_new_tab(px(28.), cx))
        });
        let beside = is_scrolling.then(|| {
            div()
                .flex_none()
                .pl(px(2.))
                .pr(OTHER_PANE + px(2. + 3.))
                .child(self.draw_new_tab(px(20.), cx))
        });
        let tabs = div()
            .named(names::TABS_SCROLL)
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .items_center()
            .px_1()
            .children(tabs)
            .children(inline);
        let menu = self.of_tab.as_ref().map(|(menu, _)| menu.clone());
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .child(tabs)
            .children(beside)
            .children(menu)
    }
}

impl Render for TabsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if header_in(window, cx) == Header::Compact {
            return div().into_any_element();
        }
        let theme = cx.theme();
        let view = cx.entity();
        div()
            .named(names::TABS)
            .w_full()
            .h(HEIGHT)
            .flex_none()
            .border_b_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.surface0)
            .child(container_query(move |size, window, cx| {
                view.update(cx, |view, cx| {
                    view.draw(size.width, window, cx).into_any_element()
                })
            }))
            .into_any_element()
    }
}

/// While it has none, its tab is as wide as this needs.
fn title(tab: &Tab) -> &str {
    let unnamed = match tab.subject {
        Subject::Agent(_) | Subject::Subagent(_) => "Agent",
        Subject::Terminal(_) => "Terminal",
        Subject::Draft(_) => "New Agent",
        Subject::File(_) | Subject::Changes | Subject::Commit(_) | Subject::Setup(_) => "",
    };
    tab.title.as_deref().unwrap_or(unnamed)
}

pub(crate) fn text_width(text: &str, size: Pixels, window: &Window) -> Pixels {
    let text = one_line(text);
    let run = window.text_style().to_run(text.len());
    let texts = window.text_system();
    texts.shape_line(text.into(), size, &[run], None).width()
}

/// With its size, for [`mark::tab`].
pub(crate) fn picture_of(
    tab: &Tab,
    color: Color,
    backdrop: &Backdrop,
    theme: &Theme,
) -> (AnyElement, Pixels) {
    let icon = match tab.subject {
        Subject::Terminal(_) => Icon::Terminal,
        Subject::Draft(_) => Icon::SquarePen,
        Subject::Changes => Icon::FileDiff,
        Subject::Commit(_) => Icon::GitCommit,
        Subject::Setup(_) => match tab.setup {
            Some(Status::Completed) => Icon::CircleCheck,
            Some(Status::Failed | Status::Blocked) => Icon::CircleAlert,
            Some(Status::Running) | None => Icon::SquareTerminal,
        },
        Subject::Agent(_) | Subject::Subagent(_) => {
            Icon::of_provider(tab.provider.as_deref().unwrap_or_default())
        }
        // It has colors of its own.
        Subject::File(_) => {
            let icon = FileIcon::new(title(tab), icon::SM);
            return (icon.into_any_element(), icon::SM);
        }
    };
    mark::tab_icon((icon, icon::SM), color, backdrop, theme)
}

pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Tells that the tab holds something that is lost with it.
pub(crate) fn draw_unsaved(tab: &Tab, theme: &Theme) -> impl IntoElement + use<> {
    div()
        .named(names::tab_unsaved(&tab.subject))
        .role(Role::Image)
        .aria_label("Unsaved changes")
        .flex_none()
        .size(UNSAVED)
        .rounded(radius::FULL)
        .bg(theme.colors.foreground_muted)
}

fn draw_tab(
    tab: &Tab,
    is_lit: bool,
    width: Pixels,
    now: &Zoned,
    window: &Window,
    theme: &Theme,
) -> Control {
    let name = names::tab(&tab.subject);
    let group = SharedString::from(name.as_str().to_owned());
    let colors = &theme.colors;
    let (hovered, foreground) = (colors.surface_hover, colors.foreground);
    let base = theme.font_sizes.base;
    let color = match tab.is_selected || is_lit {
        true => foreground,
        false => colors.foreground_muted,
    };
    let label: AnyElement = match &tab.title {
        Some(title) => div()
            // Without a name, GPUI does not color its letters under a mouse.
            .named(Name::of(name.as_str(), "title"))
            .min_w_0()
            .truncate()
            .text_size(base)
            .line_height(line_height(base, window))
            .text_color(color)
            .group_hover(group.clone(), move |text| text.text_color(foreground))
            .child(one_line(title))
            .into_any_element(),
        None => loading(colors.surface3).into_any_element(),
    };
    let whole = one_line(tab.title.as_deref().unwrap_or("Loading..."));
    let backdrop = Backdrop::of_tab(group.clone(), tab.is_selected, is_lit);
    let picture = picture_of(tab, color, &backdrop, theme);
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(whole.clone())
        .aria_selected(tab.is_selected)
        .w(width)
        .h(px(28.))
        .px_2()
        .rounded(radius::MD)
        .flex()
        .items_center()
        .gap_1()
        .map(|button| match tab.is_selected {
            true => button.bg(colors.surface_selected),
            false if is_lit => button.bg(hovered),
            false => button.group_hover(group.clone(), move |button| button.bg(hovered)),
        })
        .child(mark::tab(picture, tab.state, &backdrop, theme))
        .child(label)
        .children(tab.is_unsaved.then(|| draw_unsaved(tab, theme)));
    let says = |text: String| {
        div()
            .text_size(base)
            .line_height(line_height(base, window))
            .text_color(foreground)
            .child(text)
    };
    let details = match &tab.subject {
        Subject::Agent(id) => details_of_agent(id, tab, whole, now, window, theme),
        Subject::Terminal(_) | Subject::Subagent(_) | Subject::Draft(_) => says(whole),
        Subject::File(path) => says(path.clone()),
        Subject::Changes => says("Working tree diff".into()),
        Subject::Commit(sha) => says(sha.clone()),
        Subject::Setup(_) => says(Status::title(tab.setup).into()),
    };
    Control::new(name, button, Ring::Around(radius::MD)).details(Details {
        side: Side::Bottom,
        delay: DELAY,
        most: DETAILS,
        content: details.into_any_element(),
    })
}

/// What a tab tells while a mouse rests on it.
fn details_of_agent(
    id: &str,
    tab: &Tab,
    title: String,
    now: &Zoned,
    window: &Window,
    theme: &Theme,
) -> Div {
    let colors = &theme.colors;
    let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
    let id: String = id.chars().take(7).collect();
    let activity = tab.last_activity.map(|time| in_words(ago(time, now).0));
    div()
        .max_w(px(420.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .truncate()
                .text_size(base)
                .line_height(line_height(base, window))
                .text_color(colors.foreground)
                .child(shortened(title)),
        )
        .child(
            div()
                .flex()
                .gap_1()
                .text_size(small)
                .line_height(line_height(small, window))
                .text_color(colors.foreground_muted)
                .child(id)
                .when_some(activity, |line, activity| {
                    let dot = div().text_color(colors.foreground_extra_muted).child("·");
                    line.child(dot).child(activity)
                }),
        )
}

fn shortened(title: String) -> String {
    const MOST: usize = 80;
    if title.encode_utf16().count() <= MOST {
        return title;
    }
    let mut units = 0;
    let fits = |letter: &char| {
        units += letter.len_utf16();
        units < MOST
    };
    let start: String = title.chars().take_while(fits).collect();
    format!("{}…", start.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_title_ends_with_dots() {
        assert_eq!(shortened("a".repeat(80)), "a".repeat(80));
        assert_eq!(shortened("a".repeat(81)), format!("{}…", "a".repeat(79)));
        let spaced = format!("{} {}", "a".repeat(78), "b".repeat(9));
        assert_eq!(shortened(spaced), format!("{}…", "a".repeat(78)));
    }

    #[test]
    fn times_read_as_words() {
        for (short, long) in [("now", "just now"), ("5m", "5m ago"), ("Jan 15", "Jan 15")] {
            assert_eq!(in_words(short.into()), long);
        }
    }
}
