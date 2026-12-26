//! The list, with what it needs to scroll and to keep its times right.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, Div, Entity, EventEmitter, Keystroke, Modifiers,
    MouseDownEvent, Pixels, Point, ScrollHandle, Subscription, Task, Window, div,
    linear_color_stop, linear_gradient, point, px,
};
use jiff::Zoned;
use paseo_client::chat::Time;
use paseo_ui::button::{Place, icon_button};
use paseo_ui::control::{Press, Tooltip};
use paseo_ui::dragging::{self, Reordering};
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Menu, MenuEvent, OpenedSubmenu};
use paseo_ui::names::{Named, SIDEBAR_DISPLAY, SIDEBAR_WORKSPACES};
use paseo_ui::overlay;
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::covered_end_of_list;
use paseo_ui::shortcuts::Numbers;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast;
use paseo_workspaces::{
    Action, Arrange, Assignment, Body, Catalog, Empty, Fold, Group, GroupKey, List, More, Outcome,
    Pinned, ProjectHome, ProjectKey, Reordered, Row, RowItem, Rows, Selection, Sequence, Show,
    Shown, Trailing, Workspace, WorkspaceKey,
};

use crate::ago::{ago, until};
use crate::card::Cards;
use crate::display::{self, Display};
use crate::empty::{ADD_PROJECT, CLEAR_FILTERS, IMPORT_SESSION, Offer, loading};
use crate::group;
use crate::hosts::{Badges, Hosts, badges};
use crate::labels::{self, FormEvent, Labelling};
use crate::lifted::{self, Spread};
use crate::menu::{self, Kebab, MenuAction, ProjectAction};
use crate::moving::{Moving, is_command};
use crate::names;
use crate::renaming::{Settled, TitleField};
use crate::row::{self, Extras, Heard, Presses};
use crate::section::{self, Header};
use crate::sizes::{Item, Sizes};

const LIST_PADDING: Pixels = px(8.);
/// From here on, a title is written in its row.
const WIDE_ENOUGH_TO_RENAME: Pixels = px(992.);

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListEvent {
    Open(WorkspaceKey),
    /// Something of the menu of its row.
    Act(WorkspaceKey, Action),
    /// While the user picks out several: picks this one, or puts it back.
    Pick(WorkspaceKey),
    /// Picks everything up to this one. With all that are to see, from top to bottom.
    PickUpTo(WorkspaceKey, Vec<WorkspaceKey>),
    /// The user wrote this title in its row. Tell [`ListView::renamed`] what came of it.
    Rename(WorkspaceKey, String),
    /// Gives it a label or takes one away. Tell [`ListView::labelled`] what came of it.
    Label(WorkspaceKey, Assignment),
    /// Opens or closes a part of the list.
    Fold(Fold),
    /// "Show more" or "Show less".
    ShowWhole(Fold),
    /// `None` for one without a project.
    NewWorkspace(Option<ProjectKey>),
    AddProject,
    /// The user has not agreed to it yet. With its name.
    RemoveProject(ProjectHome, String),
    OpenProjectSettings(ProjectHome),
    /// Opens another window with the project in this folder.
    OpenWindow(String),
    /// Shows this folder in the program of the system for that.
    OpenFolder(String),
    ImportSession,
    /// Another choice for the whole list.
    Arrange(Arrange),
    /// Another choice for all rows.
    Show(Show),
    ManageLabels,
    /// The user moved something.
    Reorder(Reordered),
    /// In the browser.
    OpenPage(String),
}

impl From<Arrange> for ListEvent {
    fn from(choice: Arrange) -> Self {
        Self::Arrange(choice)
    }
}

impl From<Show> for ListEvent {
    fn from(choice: Show) -> Self {
        Self::Show(choice)
    }
}

pub struct ListView {
    /// What scrolls away with the list, see `Shell::top_of_list`.
    top: AnyView,
    pub(crate) list: List,
    pub(crate) selected: Option<WorkspaceKey>,
    pub(crate) moving: Moving,
    _moving: Subscription,
    /// What the user picked, while they pick out several.
    pub(crate) selection: Option<Selection>,
    scroll: ScrollHandle,
    clock: Rc<dyn Fn(&App) -> Zoned>,
    /// When the first of the times that are to see changes.
    tick: Option<(Time, Task<()>)>,
    /// The user just opened it, and has to see what is in it.
    opened: Option<GroupKey>,
    /// The row that the mouse is over.
    hovered: Option<WorkspaceKey>,
    pub(crate) cards: Cards,
    menu: Entity<Menu<MenuAction>>,
    /// The labels that there are.
    catalog: Catalog,
    hosts: Hosts,
    /// What the menu knows of them. `None` before the first time.
    labelling: Option<Labelling>,
    /// For a message over the end of the list.
    room: AnyView,
    /// Whose menu it is, or was last.
    about: Option<About>,
    /// The rows with a field in place of their title.
    pub(crate) fields: BTreeMap<WorkspaceKey, (Entity<TitleField>, Subscription)>,
    _menu: Subscription,
    _submenu: Subscription,
    project_menu: Entity<Menu<ProjectAction>>,
    /// Whether the app can open more than one.
    has_windows: bool,
    /// Whose menu that is, or was last.
    project: Option<ProjectKey>,
    _project_menu: Subscription,
    display: Display,
    display_menu: Entity<Menu<ListEvent>>,
    _display_menu: Subscription,
    _resized: Subscription,
    _covered: Subscription,
    _numbers: Subscription,
}

struct About {
    key: WorkspaceKey,
    /// After a right click. Otherwise it is at the three dots.
    is_at_mouse: bool,
}

impl EventEmitter<ListEvent> for ListView {}

/// The parts of the list from top to bottom, all of them directly in what scrolls.
#[derive(Default)]
struct Parts {
    parts: Vec<AnyElement>,
    /// The group that the user just opened.
    opened: Option<Opened>,
}

/// Where a group is.
enum Opened {
    Part(usize),
    /// Among the projects that can be moved.
    Project(usize),
}

impl Parts {
    fn add(&mut self, part: impl IntoElement) {
        self.parts.push(part.into_any_element());
    }

    fn space(&mut self, height: Pixels) {
        self.add(div().flex_none().h(height));
    }
}

impl ListView {
    /// `top` comes before the list, at its full width. `clock` tells the time where the user is.
    pub fn new(
        top: AnyView,
        list: List,
        clock: impl Fn(&App) -> Zoned + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let menu = menu::new(cx);
        let project_menu = menu::new_of_project(cx);
        let display_menu = display::new(cx);
        let scroll = ScrollHandle::new();
        let moving = cx.new(|cx| Reordering::new(scroll.clone(), cx));
        cx.observe(&moving, |_, _, cx| cx.notify()).detach();
        Self {
            _moving: cx.subscribe_in(&moving, window, Self::hear_moving),
            moving: Moving::new(moving),
            _display_menu: cx.subscribe(&display_menu, Self::hear_display_menu),
            display_menu,
            display: Display::default(),
            _project_menu: cx.subscribe(&project_menu, Self::hear_project_menu),
            project_menu,
            has_windows: false,
            project: None,
            _menu: cx.subscribe_in(&menu, window, Self::hear_menu),
            _submenu: cx.subscribe_in(&menu, window, Self::open_labels),
            _numbers: cx.observe(&Numbers::of(cx), |_, _, cx| cx.notify()),
            menu,
            catalog: Catalog::default(),
            hosts: Hosts::default(),
            labelling: None,
            room: toast::room_in_sidebar(cx),
            hovered: None,
            cards: Cards::default(),
            _covered: overlay::on_open(cx, Self::drop_card),
            _resized: cx.observe_window_bounds(window, |view, _, cx| {
                view.moving.own.update(cx, Reordering::cancel);
                view.leave_card(cx);
            }),
            about: None,
            fields: BTreeMap::new(),
            top,
            list,
            selected: None,
            selection: None,
            scroll,
            clock: Rc::new(clock),
            tick: None,
            opened: None,
        }
    }

    pub fn show(&mut self, list: List, selected: Option<WorkspaceKey>, cx: &mut Context<Self>) {
        let mut list = list;
        if self.moving.own.read(cx).is_dragging() {
            // Nothing moves away under the user.
            let shown = self.list.clone();
            self.moving.next = Some(std::mem::replace(&mut list, shown));
        }
        if self.list != list || self.selected != selected {
            self.list = list;
            self.selected = selected;
            self.follow_fields(cx);
            self.fill_menu(cx);
            self.fill_project_menu(cx);
            self.fill_display_menu(cx);
            cx.notify();
        }
    }

    /// What the user chose to see.
    pub fn show_display(&mut self, display: Display, cx: &mut Context<Self>) {
        if self.display != display {
            self.display = display;
            self.fill_display_menu(cx);
            cx.notify();
        }
    }

    pub fn show_hosts(&mut self, hosts: &Hosts, cx: &mut Context<Self>) {
        if self.hosts != *hosts {
            self.hosts.clone_from(hosts);
            self.fill_display_menu(cx);
            cx.notify();
        }
    }

    fn fill_display_menu(&self, cx: &mut Context<Self>) {
        let choices = &self.list.choices;
        let entries = display::entries(
            &self.display,
            choices,
            &self.hosts,
            &self.catalog,
            cx.theme(),
        );
        self.display_menu
            .update(cx, |menu, cx| menu.show(entries, cx));
    }

    /// Opens the menu for that, or closes it.
    pub fn toggle_display(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fill_display_menu(cx);
        self.display_menu
            .update(cx, |menu, cx| menu.toggle(window, cx));
        cx.notify();
    }

    pub fn is_display_open(&self, cx: &App) -> bool {
        self.display_menu.read(cx).is_open()
    }

    fn hear_display_menu(
        &mut self,
        _: Entity<Menu<ListEvent>>,
        event: &MenuEvent<ListEvent>,
        cx: &mut Context<Self>,
    ) {
        if let MenuEvent::Chosen(choice) = event {
            cx.emit(choice.clone());
        }
        cx.notify();
    }

    /// While there is a selection, a press picks a workspace and does not open it.
    pub fn show_selection(&mut self, selection: Option<&Selection>, cx: &mut Context<Self>) {
        if self.selection.as_ref() != selection {
            self.selection = selection.cloned();
            cx.notify();
        }
    }

    /// What a press on a row is for.
    fn press_row(&self, key: &WorkspaceKey, keys: Modifiers, cx: &mut Context<Self>) {
        let is_command = is_command(keys, cx);
        let key = key.clone();
        cx.emit(match (&self.selection, keys.shift) {
            (None, true) if !is_command => ListEvent::Act(key, Action::Select),
            (None, _) => ListEvent::Open(key),
            (Some(_), false) => ListEvent::Pick(key),
            (Some(_), true) => {
                let visible = shown(&self.list).map(|row| row.workspace.key.clone());
                ListEvent::PickUpTo(key, visible.collect())
            }
        });
    }

    /// The labels that workspaces can have now.
    pub fn show_labels(&mut self, catalog: &Catalog, cx: &mut Context<Self>) {
        if self.catalog != *catalog {
            self.catalog = catalog.clone();
            if let Some(labelling) = &self.labelling {
                labelling.follow(&self.catalog, cx);
            }
            self.fill_menu(cx);
            self.fill_display_menu(cx);
        }
    }

    /// The daemon has answered [`ListEvent::Label`].
    pub fn labelled(
        &mut self,
        key: &WorkspaceKey,
        own: &Assignment,
        outcome: Outcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let labelling = self.labelling.as_mut();
        let Some(labelling) = labelling.filter(|labelling| labelling.workspace == *key) else {
            return;
        };
        let is_made = labelling.settle(own, outcome, cx);
        self.fill_menu(cx);
        if is_made {
            self.menu.update(cx, |menu, cx| menu.go_back(window, cx));
        }
    }

    fn label(&self, assignment: Option<Assignment>, cx: &mut Context<Self>) {
        self.fill_menu(cx);
        if let Some((labelling, own)) = self.labelling.as_ref().zip(assignment) {
            cx.emit(ListEvent::Label(labelling.workspace.clone(), own));
        }
    }

    fn submit_label(&self, cx: &mut Context<Self>) {
        let labelling = self.labelling.as_ref();
        let own = labelling.and_then(|labelling| labelling.submit(cx));
        self.label(own, cx);
    }

    /// Begins anew with what the menu knows of labels.
    fn start_labelling(&mut self, key: &WorkspaceKey, window: &mut Window, cx: &mut Context<Self>) {
        let menu = self.menu.downgrade();
        let on_key = move |key: &Keystroke, window: &mut Window, cx: &mut App| {
            let heard = menu.update(cx, |menu, cx| menu.hear_from_content(key, window, cx));
            heard.unwrap_or(false)
        };
        let hear = |view: &mut Self, event: &FormEvent, cx: &mut Context<Self>| match event {
            FormEvent::Changed => view.fill_menu(cx),
            FormEvent::Submit => view.submit_label(cx),
        };
        let labelling = Labelling::new(key.clone(), &self.catalog, on_key, hear, window, cx);
        self.labelling = Some(labelling);
    }

    pub const fn list(&self) -> &List {
        &self.list
    }

    /// What the list knows of a workspace, if its row is to see.
    pub fn workspace(&self, key: &WorkspaceKey) -> Option<&Workspace> {
        shown(&self.list)
            .map(|row| &*row.workspace)
            .find(|own| own.key == *key)
    }

    /// The daemon agreed to a title that the user wrote in a row. `None` if it did not.
    pub fn renamed(
        &mut self,
        key: &WorkspaceKey,
        title: Option<Option<String>>,
        cx: &mut Context<Self>,
    ) {
        let field = self.fields.get(key).map(|(field, _)| field.clone());
        let is_over = match (field, title) {
            (Some(field), Some(title)) => field.update(cx, |field, _| field.accept(title)),
            _ => true,
        };
        if is_over {
            self.fields.remove(key);
            cx.notify();
        }
    }

    fn follow_fields(&mut self, cx: &mut Context<Self>) {
        let mut fields = std::mem::take(&mut self.fields);
        fields.retain(|key, (field, _)| {
            let own = self.workspace(key);
            own.is_some_and(|own| !field.update(cx, |field, _| field.follow(own)))
        });
        self.fields = fields;
    }

    fn write_title(&mut self, key: &WorkspaceKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = self.workspace(key).cloned() else {
            return;
        };
        let field = cx.new(|cx| TitleField::new(&own, window, cx));
        let heard = cx.subscribe(&field, {
            let key = key.clone();
            move |view, _, settled, cx| match settled {
                Settled::Save(title) => cx.emit(ListEvent::Rename(key.clone(), title.clone())),
                Settled::Close => {
                    view.fields.remove(&key);
                    cx.notify();
                }
            }
        });
        self.fields.insert(key.clone(), (field, heard));
        cx.notify();
    }

    fn hear_menu(
        &mut self,
        _: &Entity<Menu<MenuAction>>,
        event: &MenuEvent<MenuAction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let Some(key) = self.about.as_ref().map(|about| about.key.clone()) else {
            return;
        };
        let action = match event {
            MenuEvent::Chosen(MenuAction::Act(action)) => action,
            MenuEvent::Chosen(MenuAction::Label(choice)) => {
                let labelling = self.labelling.as_mut();
                let own = labelling.and_then(|labelling| labelling.toggle(choice));
                return self.label(own, cx);
            }
            MenuEvent::Chosen(MenuAction::CreateLabel) => return self.submit_label(cx),
            MenuEvent::Opened | MenuEvent::Closed => return,
        };
        let is_wide = window.viewport_size().width >= WIDE_ENOUGH_TO_RENAME;
        // Paseo's phone app never does it in the row.
        if *action == Action::Rename && is_wide && !cfg!(target_os = "ios") {
            self.write_title(&key, window, cx);
        } else {
            cx.emit(ListEvent::Act(key, *action));
        }
    }

    /// Both menus for labels are as new each time that they open.
    fn open_labels(
        &mut self,
        _: &Entity<Menu<MenuAction>>,
        OpenedSubmenu(name): &OpenedSubmenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(labelling) = &mut self.labelling {
            if labels::opens_form(name) {
                labelling.start_form(window, cx);
            } else {
                labelling.forget_problem();
            }
            self.fill_menu(cx);
        }
    }

    fn fill_menu(&self, cx: &mut Context<Self>) {
        let own = self
            .about
            .as_ref()
            .and_then(|about| self.workspace(&about.key));
        let entries = own.map(|own| {
            let is_open = self.selected.as_ref() == Some(&own.key);
            menu::entries(own, is_open, self.labelling.as_ref(), &self.catalog, cx)
        });
        if let Some(entries) = entries {
            self.menu.update(cx, |menu, cx| menu.show(entries, cx));
        }
    }

    /// At the mouse, or at the three dots of the row.
    fn open_menu(
        &mut self,
        key: &WorkspaceKey,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.read(cx).is_open() {
            self.menu.update(cx, |menu, cx| menu.close(window, cx));
            return;
        }
        self.about = Some(About {
            key: key.clone(),
            is_at_mouse: at.is_some(),
        });
        self.start_labelling(key, window, cx);
        self.fill_menu(cx);
        let name = match at {
            Some(_) => names::context_menu(key),
            None => names::ACTIONS,
        };
        self.menu.update(cx, |menu, cx| {
            menu.rename(name);
            match at {
                Some(at) => menu.open_at(at, window, cx),
                None => menu.open(window, cx),
            }
        });
        cx.notify();
    }

    fn project_group(&self) -> Option<(&ProjectKey, &Group)> {
        let key = self.project.as_ref()?;
        let Body::Groups(groups) = &self.list.workspaces.body else {
            return None;
        };
        let mut groups = groups.iter();
        let own = groups.find(|own| matches!(&own.key, GroupKey::Project(own) if own == key))?;
        Some((key, own))
    }

    /// Whether a project can open in a window of its own.
    pub fn offer_windows(&mut self, has_windows: bool, cx: &mut Context<Self>) {
        self.has_windows = has_windows;
        self.fill_project_menu(cx);
    }

    fn fill_project_menu(&self, cx: &mut Context<Self>) {
        let entries = self.project_group();
        let entries = entries.map(|(key, own)| menu::project_entries(key, own, self.has_windows));
        if let Some(entries) = entries {
            self.project_menu
                .update(cx, |menu, cx| menu.show(entries, cx));
        }
    }

    fn open_project_menu(
        &mut self,
        key: &ProjectKey,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.project = Some(key.clone());
        self.fill_project_menu(cx);
        self.project_menu.update(cx, |menu, cx| {
            menu.rename(names::project_menu(key));
            menu.open_at(at, window, cx);
        });
        cx.notify();
    }

    fn hear_project_menu(
        &mut self,
        _: Entity<Menu<ProjectAction>>,
        event: &MenuEvent<ProjectAction>,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let (MenuEvent::Chosen(action), Some((_, own))) = (event, self.project_group()) else {
            return;
        };
        let event = match action {
            ProjectAction::OpenSettings => {
                let home = own.homes.first().cloned();
                home.map(ListEvent::OpenProjectSettings)
            }
            ProjectAction::OpenWindow => own.near_folder.clone().map(ListEvent::OpenWindow),
            ProjectAction::OpenFolder => own.near_folder.clone().map(ListEvent::OpenFolder),
            // The app has one daemon at a time.
            ProjectAction::Remove => own.homes.first().map(|home| {
                let name = own.title.clone().unwrap_or_default();
                ListEvent::RemoveProject(home.clone(), name)
            }),
        };
        if let Some(event) = event {
            cx.emit(event);
        }
    }

    /// Whether the open menu is that of this row, and at the mouse.
    pub(crate) fn open_menu_of(&self, key: &WorkspaceKey, cx: &App) -> Option<bool> {
        let about = self.about.as_ref().filter(|about| about.key == *key)?;
        self.menu.read(cx).is_open().then_some(about.is_at_mouse)
    }

    /// Whether its row is there and can have the menu.
    fn has_menu(&self, key: &WorkspaceKey) -> bool {
        self.workspace(key).is_some_and(|own| !own.is_archiving)
    }

    fn hover(&mut self, key: &WorkspaceKey, is_on: bool, window: &Window, cx: &mut Context<Self>) {
        if is_on {
            self.hovered = Some(key.clone());
            self.open_card(key, window, cx);
        } else if self.hovered.as_ref() == Some(key) {
            self.hovered = None;
        } else {
            return;
        }
        cx.notify();
    }

    pub(crate) fn on_press(event: ListEvent, cx: &Context<Self>) -> Press {
        let view = cx.weak_entity();
        Box::new(move |_, _, cx| {
            // It is there, because somebody pressed something in it.
            let _ = view.update(cx, |view, cx| {
                if view.has_dragged(cx) {
                    return;
                }
                if let ListEvent::Fold(Fold::Group(key)) = &event {
                    view.opened = Some(key.clone());
                }
                cx.emit(event.clone());
            });
        })
    }

    /// Shows the rows of the group that is at this place, as far as its header stays.
    fn reveal(&self, opened: &Opened, cx: &App) -> bool {
        let (view, offset) = (self.scroll.bounds(), self.scroll.offset());
        let group = match opened {
            Opened::Part(at) => {
                let group = self.scroll.bounds_for_item(*at);
                group.map(|group| (group.top() + offset.y, group.bottom() + offset.y))
            }
            Opened::Project(at) => {
                let group = self.moving.own.read(cx).place_of(Sequence::Projects, *at);
                group.map(|group| (group.top(), group.bottom()))
            }
        };
        let Some((top, bottom)) = group else {
            return false;
        };
        let distance = (bottom - view.bottom()).min(top - view.top());
        if distance <= px(0.) {
            return false;
        }
        self.scroll.set_offset(point(offset.x, offset.y - distance));
        true
    }

    pub(crate) fn row(
        &self,
        row: &Row,
        is_dragged: bool,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let own = &row.workspace;
        let page = own.change.as_ref().map(|change| change.url.clone());
        let presses = Presses {
            row: Box::new(cx.listener({
                let key = own.key.clone();
                move |view, event: &ClickEvent, _, cx| {
                    if view.hears_click(&key, event, cx) {
                        view.press_row(&key, event.modifiers(), cx);
                    }
                }
            })),
            hold: Box::new(cx.listener({
                let (key, is_docked) = (own.key.clone(), !look.sizes.is_compact);
                move |view, event: &MouseDownEvent, _, cx| {
                    view.hold_row(&key, event, is_docked, cx);
                }
            })),
            open_change: Self::on_press(ListEvent::OpenPage(page.unwrap_or_default()), cx),
            hover: Box::new(cx.listener({
                let key = own.key.clone();
                move |view, is_on: &bool, window, cx| view.hover(&key, *is_on, window, cx)
            })),
            focus: Box::new(cx.listener({
                let (key, has_cards) = (own.key.clone(), !look.sizes.shows_all());
                move |view, is_on: &bool, window, cx| {
                    if has_cards {
                        view.focus_card(&key, *is_on, window, cx);
                    }
                }
            })),
            right: Box::new(cx.listener({
                let key = own.key.clone();
                move |view, event: &MouseDownEvent, window, cx| {
                    // Paseo has this only where there is a mouse.
                    if !Pointer::of(cx).is_finger() {
                        // The row would take the keyboard from the menu.
                        window.prevent_default();
                        view.open_menu(&key, Some(event.position), window, cx);
                    }
                }
            })),
        };
        let is_selected = self.selected.as_ref() == Some(&own.key);
        let extras = self.extras(own, is_dragged, look, cx);
        row::row(row, is_selected, presses, extras, look, cx).into_any_element()
    }

    fn extras(&self, own: &Workspace, is_dragged: bool, look: &Look, cx: &Context<Self>) -> Extras {
        let sizes = look.sizes;
        let key = &own.key;
        let field = self.fields.get(key).map(|(field, _)| field.clone());
        let is_open = self.open_menu_of(key, cx);
        // The menu at the three dots counts as a part of the row, wherever the mouse is in it.
        let is_hovered = field.is_none()
            && !is_dragged
            && match is_open {
                Some(is_at_mouse) => !is_at_mouse && !sizes.shows_all(),
                None => self.hovered.as_ref() == Some(key),
            };
        let is_picked = self.selection.as_ref().map(|all| all.has(key));
        let is_hovered = is_hovered && is_picked.is_none();
        let numbers = Numbers::of(cx).read(cx);
        let number = numbers.are_shown().then(|| self.list.number(key)).flatten();
        let has_kebab =
            (is_hovered || sizes.shows_all()) && is_picked.is_none() && number.is_none();
        // It is drawn on the color that a row has under the mouse.
        let is_hovered = is_hovered && (number.is_none() || own.is_archiving);
        let kebab = (has_kebab && !own.is_archiving).then(|| {
            let about = self.about.as_ref();
            let is_here = about.is_some_and(|about| about.key == *key && !about.is_at_mouse);
            let archive = (own.can_archive() && !sizes.shows_all())
                .then(|| Self::on_press(ListEvent::Act(key.clone(), Action::Archive), cx));
            let key = key.clone();
            Kebab {
                archive,
                press: Box::new(cx.listener(move |view, _, window, cx| {
                    view.open_menu(&key, None, window, cx);
                })),
                menu: is_here.then(|| self.menu.clone()),
            }
        });
        Extras {
            kebab,
            is_hovered,
            has_open_menu: is_open == Some(false) && !sizes.shows_all(),
            is_picked,
            is_dragged,
            cards: self.cards_of(own, look, cx),
            field,
            number,
        }
    }

    /// The rows and what opens more of them.
    fn rows(
        &self,
        rows: &Rows,
        fold: Fold,
        moves: Option<Sequence>,
        spread: Spread,
        look: &Look,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let mut all = self.rows_of(rows, moves, spread, look, cx);
        all.extend(rows.more.map(|more| show_more(more, fold, look.sizes, cx)));
        all
    }

    fn pinned(&self, pinned: &Pinned, look: &Look, cx: &Context<Self>) -> impl IntoElement {
        let sizes = look.sizes;
        let rows = self.rows(
            &pinned.rows,
            Fold::Pinned,
            Some(Sequence::Pinned),
            Spread::default(),
            look,
            cx,
        );
        let is_empty = rows.is_empty();
        let header = Header {
            name: names::PINNED_HEADER,
            title: "Pinned",
            is_folded: pinned.is_folded,
            is_later: false,
            is_empty,
            action: None,
        };
        let fold = Self::on_press(ListEvent::Fold(Fold::Pinned), cx);
        let last = match pinned.rows.more {
            Some(_) => Item::Link,
            None => Item::Row,
        };
        let body = (!is_empty).then(|| {
            column()
                .pt(sizes.before(Item::Row))
                .pb(sizes.after(last))
                .children(rows)
        });
        column()
            .named(names::PINNED)
            .child(section::header(header, fold, sizes, cx))
            .children(body)
    }

    fn workspaces_header(&self, look: &Look, cx: &Context<Self>) -> impl IntoElement {
        let section = &self.list.workspaces;
        let is_empty = match &section.body {
            Body::Folded(rows) => rows.leading.is_none(),
            Body::Empty(_) | Body::Groups(_) => false,
        };
        let header = Header {
            name: SIDEBAR_WORKSPACES,
            title: "Workspaces",
            is_folded: section.is_folded,
            is_later: self.list.pinned.is_some(),
            is_empty,
            // On a phone it is at the top of the sidebar.
            action: (!look.sizes.is_compact).then(|| self.display_button(look.sizes, cx)),
        };
        let fold = Self::on_press(ListEvent::Fold(Fold::Workspaces), cx);
        section::header(header, fold, look.sizes, cx)
    }

    fn display_button(&self, sizes: Sizes, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let label = "Display preferences";
        let button = icon_button(
            (SIDEBAR_DISPLAY, label),
            Icon::Sliders,
            theme.colors.foreground_muted,
            Place::Section,
            Sizing::Pointer,
            theme,
        )
        .tooltip(Tooltip::new(label, Side::Bottom))
        .takes_focus()
        .on_click(Box::new(cx.listener(|view, _, window, cx| {
            // The header behind it would close the section.
            cx.stop_propagation();
            view.toggle_display(window, cx);
        })))
        .child(self.display_menu.clone());
        let (button, width) = match sizes.is_touch() {
            // A finger can also press above it. The icon stays on the line of the title.
            true => {
                let button = button.w(px(44.)).h(px(40.)).pt_4();
                (button.mt(px(-20.)).mb(px(-4.)), px(44.))
            }
            false => (button, px(28.)),
        };
        div()
            .flex_none()
            // Its icon ends where those of the rows below end.
            .mr(px(2.) - width / 2.)
            // The header behind it stays as it is while the mouse is here.
            .block_mouse_except_scroll()
            .child(button)
            .into_any_element()
    }

    /// `moved` tells which of the projects it is that the user can move.
    fn group(
        &self,
        group: &Group,
        moved: Option<(usize, usize)>,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let fold = Fold::Group(group.key.clone());
        let project = match &group.key {
            GroupKey::Project(key) => Some(key.clone()),
            _ => None,
        };
        let new = || Self::on_press(ListEvent::NewWorkspace(project.clone()), cx);
        let press = Self::on_press(ListEvent::Fold(fold.clone()), cx);
        let menu = project.clone().map(|key| -> Heard<MouseDownEvent> {
            Box::new(
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    // Paseo has this only where there is a mouse.
                    if !Pointer::of(cx).is_finger() {
                        // The header would take the keyboard from the menu.
                        window.prevent_default();
                        view.open_project_menu(&key, event.position, window, cx);
                    }
                }),
            )
        });
        let first = project.as_ref().filter(|_| group.offers_first());
        let first = first.map(|key| {
            let title = group.title.as_deref().unwrap_or_default();
            group::link(
                names::first_workspace(key),
                "New workspace".into(),
                Some(Icon::Plus),
                Some(format!("Create a new workspace for {title}")),
                new(),
                look.sizes,
                cx,
            )
        });
        let is_dragged = moved.is_some_and(|(at, _)| self.is_dragged(&Sequence::Projects, at, cx));
        let own = project.clone().filter(|_| group.moves_rows);
        let own = own.map(Sequence::Workspaces);
        let spread = match moved.filter(|_| is_dragged) {
            Some((at, _)) => self.spread(at, group, cx),
            None => Spread::default(),
        };
        let rows = self.rows(&group.rows, fold, own, spread, look, cx);
        let header = group::header(group, press, new(), menu, is_dragged, look.sizes, cx);
        let header = header.map(|header| match moved {
            Some((at, count)) => {
                let item = (Sequence::Projects, at, count);
                dragging::handle(&self.moving.own, item, header).into_any_element()
            }
            None => header.into_any_element(),
        });
        column()
            .named(names::group(&group.key))
            .pb(look.sizes.group_end())
            .when(is_dragged, |group| {
                group
                    .opacity(lifted::OPACITY)
                    .mx(lifted::beyond_group())
                    .my(-spread.above)
                    .gap(spread.between)
                    .pb((look.sizes.group_end() + spread.end).max(px(0.)))
            })
            .children(header)
            .children((!rows.is_empty()).then(|| {
                let list = column().named(names::group_rows(&group.key));
                list.gap(spread.between).children(rows)
            }))
            .children(first)
            .into_any_element()
    }

    fn empty(empty: Empty, sizes: Sizes, cx: &Context<Self>) -> AnyElement {
        let offer =
            |offer: Offer, event| crate::empty::offer(offer, Self::on_press(event, cx), sizes, cx);
        match empty {
            Empty::Loading => loading(cx).into_any_element(),
            Empty::NoProjects => column()
                .named(names::NO_PROJECTS)
                .child(offer(ADD_PROJECT, ListEvent::AddProject))
                .child(offer(IMPORT_SESSION, ListEvent::ImportSession))
                .into_any_element(),
            Empty::Hidden => column()
                .named(names::ALL_HIDDEN)
                .child(offer(CLEAR_FILTERS, Arrange::Unfiltered.into()))
                .into_any_element(),
        }
    }

    fn parts(&self, look: &Look, cx: &Context<Self>) -> Parts {
        let sizes = look.sizes;
        let mut parts = Parts::default();
        parts.add(div().flex_none().mx(-LIST_PADDING).child(self.top.clone()));
        if self.list.is_starting {
            parts.add(loading(cx));
            return parts;
        }
        if !sizes.is_compact {
            // The line above it is higher for a finger.
            parts.space(px(if sizes.is_touch() { 4. } else { 10. }));
        }
        if let Some(pinned) = &self.list.pinned {
            parts.add(self.pinned(pinned, look, cx));
        }
        parts.add(self.workspaces_header(look, cx));
        match &self.list.workspaces.body {
            Body::Folded(rows) => {
                if let Some(row) = &rows.leading {
                    let body = column()
                        .pt(sizes.before(Item::Row))
                        .pb(sizes.after(Item::Row));
                    parts.add(body.child(self.row(row, false, look, cx)));
                }
            }
            Body::Empty(empty) => {
                parts.space(sizes.before(Item::Row));
                parts.add(Self::empty(*empty, sizes, cx));
            }
            Body::Groups(groups) => {
                let has_headers = groups.iter().all(|group| group.key != GroupKey::All);
                parts.space(sizes.before(if has_headers { Item::Group } else { Item::Row }));
                let is_opened =
                    |group: &Group| self.opened.as_ref() == Some(&group.key) && !group.is_folded;
                let moves = |group: &&Group| matches!(group.key, GroupKey::Project(_));
                for group in groups.iter().filter(|group| !moves(group)) {
                    if is_opened(group) {
                        parts.opened = Some(Opened::Part(parts.parts.len()));
                    }
                    parts.add(self.group(group, None, look, cx));
                }
                let projects: Vec<_> = groups.iter().filter(moves).collect();
                if let Some(at) = projects.iter().position(|group| is_opened(group)) {
                    parts.opened = Some(Opened::Project(at));
                }
                let count = projects.len();
                let projects = projects.into_iter().enumerate();
                let projects =
                    projects.map(|(at, group)| self.group(group, Some((at, count)), look, cx));
                let projects = projects.collect();
                parts.add(
                    self.moving
                        .own
                        .read(cx)
                        .items(&Sequence::Projects, projects),
                );
            }
        }
        parts
    }

    /// Draws the list again when the first of its times changes.
    fn follow_time(&mut self, look: &Look, cx: &Context<Self>) {
        let changes = shown(&self.list).filter_map(|row| ago(row.workspace.since?, &look.now).1);
        let first = changes.min_by_key(|Time(time)| *time);
        if self.tick.as_ref().map(|(due, _)| *due) == first {
            return;
        }
        self.tick = first.map(|due| {
            let wait = cx.background_executor().timer(until(due, &look.now));
            let task = cx.spawn(async move |view, cx| {
                wait.await;
                let _ = view.update(cx, |view: &mut Self, cx| {
                    view.tick = None;
                    cx.notify();
                });
            });
            (due, task)
        });
    }
}

/// What is the same for all of the list while it is drawn.
pub(crate) struct Look {
    pub(crate) line: Pixels,
    pub(crate) title_line: Pixels,
    pub(crate) sizes: Sizes,
    pub(crate) now: Zoned,
    pub(crate) shown: Shown,
    /// Empty if the rows do not tell where they are.
    pub(crate) badges: Badges,
}

fn column() -> Div {
    div().flex_none().flex().flex_col()
}

/// Every row that is to see.
fn shown(list: &List) -> impl Iterator<Item = &Row> {
    let pinned = list.pinned.iter().map(|pinned| &pinned.rows);
    let (folded, groups) = match &list.workspaces.body {
        Body::Folded(rows) => (Some(rows), &[][..]),
        Body::Empty(_) => (None, &[][..]),
        Body::Groups(groups) => (None, &groups[..]),
    };
    let rows = pinned.chain(folded);
    let rows = rows.chain(groups.iter().map(|group| &group.rows));
    rows.flat_map(|rows| rows.leading.iter().chain(&rows.shown))
}

fn show_more(more: More, fold: Fold, sizes: Sizes, cx: &Context<ListView>) -> AnyElement {
    let name = match &fold {
        Fold::Group(key) => names::group_more(key),
        Fold::Pinned | Fold::Workspaces => names::PINNED_MORE,
    };
    let text = if more.is_open {
        "Show less".into()
    } else {
        format!("Show {} more", more.hidden)
    };
    let press = ListView::on_press(ListEvent::ShowWhole(fold), cx);
    group::link(name, text, None, None, press, sizes, cx).into_any_element()
}

impl Render for ListView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look {
            line: line_height(cx.theme().font_sizes.sm, window),
            title_line: line_height(cx.theme().font_sizes.base, window),
            sizes: Sizes::new(window, cx),
            now: (self.clock)(cx),
            shown: self.display.shown.clone(),
            badges: match self.list.tells_hosts && self.display.shown.items.has(RowItem::Host) {
                true => badges(&self.hosts),
                false => Badges::default(),
            },
        };
        let has_times = look.shown.trailing == Trailing::Time;
        if !has_times || (look.sizes.shows_all() && self.selection.is_none()) {
            self.tick = None;
        } else {
            self.follow_time(&look, cx);
        }
        let about = self.about.as_ref();
        let is_at_mouse = about.is_some_and(|about| about.is_at_mouse);
        if self.menu.read(cx).is_open() && about.is_none_or(|about| !self.has_menu(&about.key)) {
            let menu = self.menu.clone();
            window.defer(cx, move |window, cx| {
                menu.update(cx, |menu, cx| menu.close(window, cx));
            });
        }
        if self.project_menu.read(cx).is_open() && self.project_group().is_none() {
            let menu = self.project_menu.clone();
            window.defer(cx, move |window, cx| {
                menu.update(cx, |menu, cx| menu.close(window, cx));
            });
        }
        self.check_card(&look, cx);
        self.moving
            .own
            .update(cx, |own, cx| own.advance(window, cx));
        let mut parts = self.parts(&look, cx);
        if let Some(opened) = parts.opened.take() {
            self.opened = None;
            // Its rows have no places before they are drawn.
            cx.defer_in(window, move |view, _, cx| {
                if view.reveal(&opened, cx) {
                    cx.notify();
                }
            });
        }
        parts.add(self.room.clone());
        parts.space(covered_end_of_list(window));
        let color = cx.theme().colors.surface_sidebar;
        // Rows fade below the line above them.
        let scrim = div()
            .named(names::TOP_SCRIM)
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(16.))
            .bg(linear_gradient(
                180.,
                linear_color_stop(color, 0.),
                linear_color_stop(color.alpha(0.), 1.),
            ));
        div()
            .relative()
            .size_full()
            .child(dragging::follow(&self.moving.own))
            .child(
                column()
                    .named(names::LIST)
                    .size_full()
                    .px(LIST_PADDING)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll(cx.listener(|view, _, _, cx| view.leave_card(cx)))
                    .children(parts.parts)
                    .child(self.moving.own.read(cx).end()),
            )
            .when(!look.sizes.is_compact, |list| list.child(scrim))
            .children(is_at_mouse.then(|| self.menu.clone()))
            .child(self.project_menu.clone())
            // Its button is at the top of the sidebar then, and it comes from the end of the window.
            .children(look.sizes.is_compact.then(|| self.display_menu.clone()))
    }
}
