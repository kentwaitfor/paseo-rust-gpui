//! The row with the tabs of an open workspace.
//!
//! In a narrow window the original has a list in the header in its place.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, DispatchPhase, Div, Entity, EventEmitter, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Role, ScrollHandle, SharedString, Stateful,
    Subscription, WeakEntity, Window, canvas, container_query, div, linear_color_stop,
    linear_gradient, px,
};
use jiff::Zoned;
use paseo_content::links::{full_path, relative_path};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Details, Press, Ring};
use paseo_ui::file_icon::FileIcon;
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::grab::moves_window;
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Header, Sizing};
use paseo_ui::loader::spinner_of;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{buttons_beside_tabs, header_in};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_workspaces::worktree_setup::Status;
use paseo_workspaces::{Closing, Dock, ExplorerView, PaneId, Subject, Tab, share_row};

use crate::ago::{ago, in_words};
use crate::archived::ArchivedEvent;
use crate::mark::{self, Backdrop};
use crate::names;
use crate::new_tab_menu::{NewTab, NewTabs, new_tabs};
use crate::page_icon::PageIcon;
use crate::pane_buttons::{
    self, FOR_EXIT, FOR_MAXIMIZE, FOR_MENU, exit_focus_mode, opens_menu, pane_buttons,
};
use crate::panes::PanesView;
use crate::shade::shades;
use crate::sizes::Sizes;
use crate::tab_dragging::spot;

/// With the line below it.
pub(crate) const HEIGHT: Pixels = px(36.);
/// The place of the button for a new tab.
const FOR_NEW_TAB: f32 = 36.;
/// The space beside a tab, half of that between two of them.
const BESIDE: Pixels = px(2.);
/// How wide the mark is that shows where a dragged tab would go.
const MARK: Pixels = px(4.);
/// Of a tab that the user drags.
const DRAGGED: f32 = 0.3;
/// How much of a tab the cross and the fade before it take.
const OVER_TITLE: Pixels = px(48.);
/// The part of that in which the title fades.
const FADE: f32 = 0.55;
/// What a title gets beyond what its letters need.
pub(crate) const SPARE: f32 = 4.;
const UNSAVED: Pixels = px(8.);
/// What the dot takes, with the space before it.
const FOR_UNSAVED: f32 = 8. + 4.;
/// Of the bar that stands for a title.
const LOADING: Pixels = px(96.);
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
    /// Another pane on this side of the one with this row.
    Split(paseo_workspaces::Side),
    /// Bring back what is around the panes.
    ExitFocusMode,
    /// The user wants to change the terminal profiles.
    EditProfiles,
    Archived(ArchivedEvent),
}

/// What this device does with files of the workspace. Nothing, if the daemon is on another one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NearFiles {
    /// The program that shows files in their folders.
    pub file_manager: Option<SharedString>,
    pub opens_by_default: bool,
}

/// The row of a pane, or that of the explorer.
pub struct TabsView {
    dock: Dock,
    tabs: Vec<Tab>,
    /// Of the workspace.
    folder: Option<String>,
    near: NearFiles,
    /// Those that close, or would if the user says yes.
    closing: BTreeSet<Subject>,
    scroll: ScrollHandle,
    clock: Rc<dyn Fn(&App) -> Zoned>,
    new_tab: Entity<Menu<TabsEvent>>,
    split: Entity<Menu<TabsEvent>>,
    /// Where the row is, if there can be others.
    pane: Option<(PaneId, WeakEntity<PanesView>)>,
    can_reopen: bool,
    new: NewTabs,
    /// Of the tab that had the last right click.
    of_tab: Option<(Entity<Menu<TabsEvent>>, Subscription)>,
    /// It looks as if the mouse were on it since its menu opened, until the mouse leaves it.
    lit: Option<Subject>,
    _heard: [Subscription; 2],
    _panes: Option<Subscription>,
}

impl EventEmitter<TabsEvent> for TabsView {}

impl TabsView {
    /// `clock` tells the time where the user is.
    pub fn new(clock: impl Fn(&App) -> Zoned + 'static, cx: &mut Context<Self>) -> Self {
        let new_tab = cx.new(|cx| {
            let mut menu = Menu::new(names::NEW_TAB_MENU, Opens::Below, cx).least_width(px(200.));
            menu.show(vec![], cx);
            menu
        });
        let split = cx.new(pane_buttons::menu);
        let own = Self {
            dock: Dock::Main,
            _heard: [&new_tab, &split].map(|menu| cx.subscribe(menu, Self::hear_menu)),
            _panes: None,
            pane: None,
            split,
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
        };
        own.show_new_tabs(cx);
        own
    }

    /// This row is in a pane. It can then tell which one has the focus, and the user can drag its
    /// tabs to others.
    pub fn in_pane(&mut self, pane: PaneId, panes: &Entity<PanesView>, cx: &mut Context<Self>) {
        self.pane = Some((pane, panes.downgrade()));
        self._panes = Some(cx.observe(panes, |_, _, cx| cx.notify()));
        cx.notify();
    }

    /// This row is in the explorer. There it is to see in narrow windows too.
    pub fn in_explorer(&mut self, pane: PaneId, panes: &Entity<PanesView>, cx: &mut Context<Self>) {
        self.dock = Dock::Explorer;
        self.in_pane(pane, panes, cx);
        self.show_new_tabs(cx);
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
        self.show_new_tabs(cx);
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
        let tabs = self.tabs.iter().map(|tab| &tab.subject);
        let now = (self.clock)(cx);
        let entries = new_tabs(self.dock, tabs, self.can_reopen, &self.new, &now);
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
            MenuEvent::Opened => {
                // Time has gone on.
                self.show_new_tabs(cx);
                cx.notify();
            }
            MenuEvent::Closed => cx.notify(),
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

    /// After its menu, nothing tells that the mouse leaves the tab if it was not above it any more.
    fn unlit_elsewhere(subject: &Subject, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (view, subject) = (cx.weak_entity(), subject.clone());
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && !bounds.contains(&event.position) {
                        // Without the row there is no tab.
                        let _ = view.update(cx, |view, cx| view.left(&subject, cx));
                    }
                });
            },
        )
        .absolute()
        .size_full()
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
            Subject::Subagent(_) | Subject::Browser(_) => vec![],
            Subject::File(path) => self.entries_of_file(subject, path),
            Subject::Changes(_)
            | Subject::Commit(_)
            | Subject::Setup(_)
            | Subject::View(_)
            | Subject::New(_) => vec![],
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
    fn draw_cross(
        &self,
        tab: &Tab,
        look: Look,
        group: SharedString,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let fills = Fills::of(self.dock, cx.theme());
        let filled = match look.is_live {
            true => fills.live,
            false => fills.hovered,
        };
        let is_closing = self.closing.contains(&tab.subject);
        let is_lit = look.is_lit;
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
        let label = "New tab";
        let name = match self.dock {
            Dock::Main => names::NEW_TAB,
            Dock::Explorer => names::EXPLORER_NEW_TAB,
        };
        opens_menu((name, label), Icon::Plus, size, &self.new_tab, cx)
    }

    /// The workspace has the whole window, and this row is at its top.
    fn has_focus_mode(&self, cx: &App) -> bool {
        if self.dock == Dock::Explorer {
            return false;
        }
        let panes = self.pane.as_ref().and_then(|(_, panes)| panes.upgrade());
        panes.is_some_and(|panes| panes.read(cx).has_focus_mode())
    }

    /// Hides the other panes, or brings them back. `None` without another one.
    fn maximizes(&self, cx: &App) -> Option<(bool, Press)> {
        let (pane, panes) = self.pane.clone().filter(|_| self.dock == Dock::Main)?;
        let is_maximized = panes.upgrade()?.read(cx).is_maximized(&pane)?;
        let press: Press = Box::new(move |_, _, cx| {
            // They are there, because somebody pressed something in one.
            let _ = panes.update(cx, |panes, cx| panes.toggle_maximized(&pane, cx));
        });
        Some((is_maximized, press))
    }

    /// Tells where a tab is, and where the user can take hold of it.
    fn measure(&self, tab: &Tab, frame: Stateful<Div>) -> Stateful<Div> {
        let Some((pane, panes)) = self.pane.clone() else {
            return frame;
        };
        let (own, holding, subject) = (tab.clone(), panes.clone(), tab.subject.clone());
        let measure = canvas(
            move |bounds, _, cx| {
                let Some(panes) = panes.upgrade() else {
                    return;
                };
                let mut place = spot(bounds);
                place.left -= f64::from(BESIDE);
                place.width += 2. * f64::from(BESIDE);
                let mut places = panes.read(cx).places.borrow_mut();
                places.rows.entry(pane).or_default().push((subject, place));
            },
            |_, (), _, _| (),
        );
        frame.child(measure.absolute().size_full()).on_mouse_down(
            MouseButton::Left,
            move |event, window, cx| {
                let _ = holding.update(cx, |panes, _| panes.hold_tab(&own, event.position, window));
            },
        )
    }

    /// The keyboard takes hold of it too. While it has one, the keys press the tab as usual.
    fn held_by_keys(&self, tab: &Tab, button: Control) -> Control {
        let Some((_, panes)) = self.pane.clone() else {
            return button;
        };
        let tab = tab.clone();
        button.on_key(move |event, window, cx| {
            if !matches!(event.keystroke.key.as_str(), "space" | "enter") {
                return;
            }
            let holds = panes.update(cx, |panes, cx| panes.lift_tab(&tab, window, cx));
            if holds.unwrap_or(false) {
                window.prevent_default();
                cx.stop_propagation();
            }
        })
    }

    fn draw(&self, room: Pixels, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let sizes = Sizes::new(window, cx);
        let titles = self.tabs.iter().map(|tab| {
            let letters = text_width(title(tab), theme.font_sizes.base, window);
            let dot = if tab.is_unsaved { FOR_UNSAVED } else { 0. };
            // A browser tells the width in whole points, the nearest ones.
            f32::from(letters.round()) + SPARE + dot
        });
        let has_focus_mode = self.has_focus_mode(cx);
        let maximizes = self.maximizes(cx);
        let for_buttons = match (has_focus_mode, &maximizes) {
            _ if self.dock == Dock::Explorer => FOR_NEW_TAB,
            (true, _) => FOR_NEW_TAB + FOR_EXIT,
            (false, Some(_)) => FOR_NEW_TAB + FOR_MENU + FOR_MAXIMIZE,
            (false, None) => FOR_NEW_TAB + FOR_MENU,
        };
        let room = f32::from(room) - for_buttons;
        let panes = self.pane.as_ref();
        let panes = panes.and_then(|(pane, panes)| Some((pane, panes.upgrade()?)));
        let panes = panes.as_ref().map(|(pane, panes)| (*pane, panes.read(cx)));
        let is_focused = panes.is_none_or(|(pane, panes)| {
            // The one of the explorer never gets the focus.
            self.dock == Dock::Explorer || panes.is_focused(pane)
        });
        let dragged = panes.and_then(|(_, panes)| panes.dragged_tab());
        let mark = panes.and_then(|(pane, panes)| panes.mark_in(pane));
        if let Some((pane, panes)) = panes {
            let mut scrolls = panes.scrolls.borrow_mut();
            scrolls.insert(pane.clone(), self.scroll.clone());
        }
        let count = self.tabs.len();
        let shared = share_row(room, &titles.collect::<Vec<_>>(), sizes.is_compact);
        let is_scrolling = shared.scrolls;
        let height = sizes.chip();
        let now = (self.clock)(cx);
        let tabs = self.tabs.iter().zip(shared.widths).enumerate();
        let tabs = tabs.map(|(at, (tab, width))| {
            let look = Look {
                is_live: tab.is_selected && is_focused,
                is_quiet: tab.is_selected && !is_focused,
                is_lit: self.lit.as_ref() == Some(&tab.subject),
            };
            let button = draw_tab(
                tab,
                look,
                (px(width), height),
                &now,
                self.dock,
                window,
                theme,
            );
            let line = || {
                let line = div()
                    .named(names::DROP_MARK)
                    .absolute()
                    .top(px(2.))
                    .bottom(px(2.));
                line.w(MARK).rounded(radius::FULL).bg(theme.colors.accent)
            };
            let beyond = -BESIDE - MARK / 2.;
            let before = (mark == Some(at)).then(|| line().left(beyond));
            let after = at + 1 == count && mark == Some(count);
            let after = after.then(|| line().right(beyond));
            let group = SharedString::from(names::tab(&tab.subject).as_str().to_owned());
            let (menu, close) = (tab.subject.clone(), tab.subject.clone());
            let left = tab.subject.clone();
            let button = button.on_click(Self::on_press(TabsEvent::Select(menu.clone()), cx));
            let button = self.held_by_keys(tab, button);
            let has_cross = !sizes.is_compact && tab.subject.has_cross();
            let cross = has_cross.then(|| self.draw_cross(tab, look, group.clone(), cx));
            let frame = div().named(Name::of(group.as_ref(), "frame"));
            self.measure(tab, frame)
                .group(group)
                .relative()
                .flex_none()
                .mx(BESIDE)
                .when(dragged == Some(&tab.subject), |frame| {
                    frame.opacity(DRAGGED)
                })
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
                .children(cross)
                .children(look.is_lit.then(|| Self::unlit_elsewhere(&tab.subject, cx)))
                .children(before)
                .children(after)
        });
        let inline = (!is_scrolling).then(|| {
            div()
                .flex_none()
                .px_1()
                .child(self.draw_new_tab(height, cx))
        });
        let beside_size = px(if sizes.is_touch() { 44. } else { 20. });
        let beside = is_scrolling.then(|| self.draw_new_tab(beside_size, cx).into_any_element());
        let split = self.dock == Dock::Main && !has_focus_mode;
        let split = split.then_some(&self.split);
        let has_buttons = beside.is_some() || maximizes.is_some() || split.is_some();
        let beside = has_buttons.then(|| pane_buttons(beside, maximizes, split, cx));
        let exit = has_focus_mode
            .then(|| exit_focus_mode(Self::on_press(TabsEvent::ExitFocusMode, cx), cx));
        let (scroll, behind) = match self.dock {
            Dock::Main => (names::TABS_SCROLL, theme.colors.surface0),
            Dock::Explorer => (names::EXPLORER_TABS_SCROLL, theme.colors.surface_sidebar),
        };
        let shades = is_scrolling.then(|| shades(&self.scroll, behind));
        let tabs = div()
            .named(scroll)
            .size_full()
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .items_center()
            .px_1()
            .children(tabs)
            .children(inline);
        let tabs = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(tabs)
            .children(shades.into_iter().flatten());
        let menu = self.of_tab.as_ref().map(|(menu, _)| menu.clone());
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .children(exit)
            .child(keeps_window(tabs))
            .children(beside.map(|beside| keeps_window(div().flex_none()).child(beside)))
            .children(menu)
    }
}

impl Render for TabsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.dock == Dock::Main && header_in(window, cx) == Header::Compact {
            return div().into_any_element();
        }
        let theme = cx.theme();
        let view = cx.entity();
        let tabs = container_query(move |size, window, cx| {
            view.update(cx, |view, cx| {
                view.draw(size.width, window, cx).into_any_element()
            })
        });
        // What is around it has a color, a height and a line below.
        if self.dock == Dock::Explorer {
            let row = div().named(names::EXPLORER_TABS).size_full().pb(px(1.));
            return row.child(tabs).into_any_element();
        }
        // They are over the row then.
        let has_focus_mode = self.has_focus_mode(cx);
        let (left, right) = match has_focus_mode {
            true => buttons_beside_tabs(window, cx),
            false => (0., 0.),
        };
        let row = div()
            .named(names::TABS)
            .w_full()
            .h(HEIGHT)
            .flex_none()
            .border_b_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.surface0)
            .child(tabs);
        let around = div().w_full().flex_none().pl(px(left)).pr(px(right));
        match has_focus_mode {
            true => moves_window(around).child(row).into_any_element(),
            false => row.into_any_element(),
        }
    }
}

/// What moves the window does not do so by this part of it.
fn keeps_window(part: Div) -> Div {
    part.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn loading(color: Color) -> Div {
    let bar = div().w(LOADING).min_w_0().h(px(10.));
    bar.rounded(radius::FULL).bg(color).opacity(0.9)
}

/// While it has none, its tab is as wide as this needs.
fn title(tab: &Tab) -> &str {
    let unnamed = match tab.subject {
        Subject::Agent(_) | Subject::Subagent(_) => "Agent",
        Subject::Terminal(_) => "Terminal",
        Subject::Draft(_) => "New Agent",
        Subject::New(_) => "New tab",
        Subject::Browser(_) => "Browser",
        Subject::View(ExplorerView::PullRequest) => "Pull request",
        Subject::File(_)
        | Subject::Changes(_)
        | Subject::Commit(_)
        | Subject::Setup(_)
        | Subject::View(_) => "",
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
        Subject::New(_) => Icon::Plus,
        Subject::Changes(_) => Icon::FileDiff,
        Subject::Commit(_) => Icon::GitCommit,
        Subject::View(ExplorerView::Files) => Icon::Files,
        Subject::View(ExplorerView::Changes) => Icon::FileDiff,
        Subject::View(ExplorerView::PullRequest) => Icon::GitPullRequest,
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
        Subject::Browser(ref id) => {
            let (globe, size) = mark::tab_icon((Icon::Globe, icon::SM), color, backdrop, theme);
            return (PageIcon::new(id, size, globe).into_any_element(), size);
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

/// How a tab looks, besides what it shows.
#[derive(Debug, Clone, Copy)]
struct Look {
    /// It is to see in the pane with the focus.
    is_live: bool,
    /// It is to see in another one.
    is_quiet: bool,
    /// It looks as if the mouse were on it.
    is_lit: bool,
}

/// What fills a tab.
struct Fills {
    hovered: Color,
    live: Color,
}

impl Fills {
    fn of(dock: Dock, theme: &Theme) -> Self {
        let colors = &theme.colors;
        let (hovered, live) = match dock {
            Dock::Main => (colors.surface_hover, colors.surface_selected),
            Dock::Explorer => (
                colors.surface_sidebar_hover,
                colors.surface_sidebar_selected,
            ),
        };
        Self { hovered, live }
    }
}

fn draw_tab(
    tab: &Tab,
    look: Look,
    (width, height): (Pixels, Pixels),
    now: &Zoned,
    dock: Dock,
    window: &Window,
    theme: &Theme,
) -> Control {
    let name = names::tab(&tab.subject);
    let group = SharedString::from(name.as_str().to_owned());
    let colors = &theme.colors;
    let Fills { hovered, live } = Fills::of(dock, theme);
    let foreground = colors.foreground;
    let base = theme.font_sizes.base;
    let is_filled = look.is_lit || look.is_quiet;
    let color = match look.is_live || look.is_lit {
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
    let told = one_line(&told(tab));
    let backdrop = Backdrop::of_tab(group.clone(), dock, look.is_live, is_filled);
    let picture = picture_of(tab, color, &backdrop, theme);
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(told.clone())
        .aria_selected(tab.is_selected)
        .w(width)
        .h(height)
        .px_2()
        .rounded(radius::MD)
        .flex()
        .items_center()
        .gap_1()
        .map(|button| match look.is_live {
            true => button.bg(live),
            false if is_filled => button.bg(hovered),
            false => button.group_hover(group.clone(), move |button| button.bg(hovered)),
        })
        .child(mark::tab(picture, tab.state, &backdrop, theme))
        .child(label)
        .children(tab.is_unsaved.then(|| draw_unsaved(tab, theme)));
    let details = match &tab.subject {
        Subject::Agent(id) => details_of_agent(id, tab, told, now, window, theme),
        _ => div()
            .text_size(base)
            .line_height(line_height(base, window))
            .text_color(foreground)
            .child(told),
    };
    Control::new(name, button, Ring::Around(radius::MD)).details(Details {
        side: Side::Bottom,
        delay: DELAY,
        most: DETAILS,
        content: details.into_any_element(),
    })
}

/// What a tab says of itself to somebody who does not see it, or rests the mouse on it.
fn told(tab: &Tab) -> String {
    let Some(title) = &tab.title else {
        return "Loading...".into();
    };
    match &tab.subject {
        Subject::File(path) => path.clone(),
        Subject::Changes(_) | Subject::View(ExplorerView::Changes) => "Working tree diff".into(),
        Subject::View(ExplorerView::Files) => "Browse workspace files".into(),
        Subject::Commit(sha) => sha.clone(),
        Subject::Browser(_) => tab.address.as_ref().unwrap_or(title).clone(),
        Subject::Setup(_) => Status::title(tab.setup).into(),
        Subject::Agent(_)
        | Subject::Terminal(_)
        | Subject::Subagent(_)
        | Subject::Draft(_)
        | Subject::View(ExplorerView::PullRequest)
        | Subject::New(_) => title.clone(),
    }
}

/// What the tab of an agent tells while a mouse rests on it.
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
