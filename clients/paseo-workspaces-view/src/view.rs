//! The list, with what it needs to scroll and to keep its times right.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Context, Div, EventEmitter, Pixels, ScrollHandle, Task, Window, div,
    linear_color_stop, linear_gradient, point, px,
};
use jiff::Zoned;
use paseo_client::chat::Time;
use paseo_ui::button::{Place, icon_button};
use paseo_ui::control::{Press, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Named, SIDEBAR_DISPLAY, SIDEBAR_WORKSPACES};
use paseo_ui::shell::covered_end_of_list;
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::{
    Body, Empty, Fold, Group, GroupKey, List, More, Pinned, ProjectKey, Row, Rows, WorkspaceKey,
};

use crate::ago::{ago, until};
use crate::empty::{ADD_PROJECT, CLEAR_FILTERS, IMPORT_SESSION, Offer, loading};
use crate::group;
use crate::names;
use crate::row::{self, Presses};
use crate::section::{self, Header};
use crate::sizes::{GROUP_END, Item, Sizes};

const LIST_PADDING: Pixels = px(8.);

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListEvent {
    Open(WorkspaceKey),
    /// Opens or closes a part of the list.
    Fold(Fold),
    /// "Show more" or "Show less".
    ShowWhole(Fold),
    /// `None` for one without a project.
    NewWorkspace(Option<ProjectKey>),
    AddProject,
    ImportSession,
    ClearFilters,
    /// In the browser.
    OpenPage(String),
}

pub struct ListView {
    /// What scrolls away with the list, see `Shell::top_of_list`.
    top: AnyView,
    list: List,
    selected: Option<WorkspaceKey>,
    scroll: ScrollHandle,
    clock: Rc<dyn Fn(&App) -> Zoned>,
    /// When the first of the times that are to see changes.
    tick: Option<(Time, Task<()>)>,
    /// The user just opened it, and has to see what is in it.
    opened: Option<GroupKey>,
}

impl EventEmitter<ListEvent> for ListView {}

/// The parts of the list from top to bottom, all of them directly in what scrolls.
#[derive(Default)]
struct Parts {
    parts: Vec<AnyElement>,
    /// Where the group is that the user just opened.
    opened: Option<usize>,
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
    pub fn new(top: AnyView, list: List, clock: impl Fn(&App) -> Zoned + 'static) -> Self {
        Self {
            top,
            list,
            selected: None,
            scroll: ScrollHandle::new(),
            clock: Rc::new(clock),
            tick: None,
            opened: None,
        }
    }

    pub fn show(&mut self, list: List, selected: Option<WorkspaceKey>, cx: &mut Context<Self>) {
        if self.list != list || self.selected != selected {
            self.list = list;
            self.selected = selected;
            cx.notify();
        }
    }

    fn on_press(event: ListEvent, cx: &Context<Self>) -> Press {
        let view = cx.weak_entity();
        Box::new(move |_, _, cx| {
            // It is there, because somebody pressed something in it.
            let _ = view.update(cx, |view, cx| {
                if let ListEvent::Fold(Fold::Group(key)) = &event {
                    view.opened = Some(key.clone());
                }
                cx.emit(event.clone());
            });
        })
    }

    /// Shows the rows of the group that is at this place, as far as its header stays.
    fn reveal(&self, at: usize) -> bool {
        let Some(group) = self.scroll.bounds_for_item(at) else {
            return false;
        };
        let (view, offset) = (self.scroll.bounds(), self.scroll.offset());
        let hidden = group.bottom() + offset.y - view.bottom();
        let distance = hidden.min(group.top() + offset.y - view.top());
        if distance <= px(0.) {
            return false;
        }
        self.scroll.set_offset(point(offset.x, offset.y - distance));
        true
    }

    fn row(&self, row: &Row, look: &Look, cx: &Context<Self>) -> AnyElement {
        let own = &row.workspace;
        let page = own.change.as_ref().map(|change| change.url.clone());
        let presses = Presses {
            open: Self::on_press(ListEvent::Open(own.key.clone()), cx),
            open_change: Self::on_press(ListEvent::OpenPage(page.unwrap_or_default()), cx),
        };
        let is_selected = self.selected.as_ref() == Some(&own.key);
        row::row(row, is_selected, presses, look.sizes, &look.now, cx).into_any_element()
    }

    /// The rows and what opens more of them.
    fn rows(&self, rows: &Rows, fold: Fold, look: &Look, cx: &Context<Self>) -> Vec<AnyElement> {
        let shown = rows.leading.iter().chain(&rows.shown);
        let mut all: Vec<_> = shown.map(|row| self.row(row, look, cx)).collect();
        all.extend(rows.more.map(|more| show_more(more, fold, look.sizes, cx)));
        all
    }

    fn pinned(&self, pinned: &Pinned, look: &Look, cx: &Context<Self>) -> impl IntoElement {
        let sizes = look.sizes;
        let rows = self.rows(&pinned.rows, Fold::Pinned, look, cx);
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
            action: (!look.sizes.is_touch()).then(|| display_button(cx)),
        };
        let fold = Self::on_press(ListEvent::Fold(Fold::Workspaces), cx);
        section::header(header, fold, look.sizes, cx)
    }

    fn group(&self, group: &Group, look: &Look, cx: &Context<Self>) -> impl IntoElement {
        let fold = Fold::Group(group.key.clone());
        let project = match &group.key {
            GroupKey::Project(key) => Some(key.clone()),
            _ => None,
        };
        let new = || Self::on_press(ListEvent::NewWorkspace(project.clone()), cx);
        let press = Self::on_press(ListEvent::Fold(fold.clone()), cx);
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
        let rows = self.rows(&group.rows, fold, look, cx);
        column()
            .named(names::group(&group.key))
            .pb(GROUP_END)
            .children(group::header(group, press, new(), look.sizes, cx))
            .children(
                (!rows.is_empty())
                    .then(|| column().named(names::group_rows(&group.key)).children(rows)),
            )
            .children(first)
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
                .child(offer(CLEAR_FILTERS, ListEvent::ClearFilters))
                .into_any_element(),
        }
    }

    fn parts(&self, look: &Look, cx: &Context<Self>) -> Parts {
        let sizes = look.sizes;
        let mut parts = Parts::default();
        parts.add(div().flex_none().mx(-LIST_PADDING).child(self.top.clone()));
        if !sizes.is_touch() {
            parts.space(px(10.));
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
                    parts.add(body.child(self.row(row, look, cx)));
                }
            }
            Body::Empty(empty) => {
                parts.space(sizes.before(Item::Row));
                parts.add(Self::empty(*empty, sizes, cx));
            }
            Body::Groups(groups) => {
                let has_headers = groups.iter().all(|group| group.key != GroupKey::All);
                parts.space(sizes.before(if has_headers { Item::Group } else { Item::Row }));
                for group in groups {
                    if self.opened.as_ref() == Some(&group.key) && !group.is_folded {
                        parts.opened = Some(parts.parts.len());
                    }
                    parts.add(self.group(group, look, cx));
                }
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
struct Look {
    sizes: Sizes,
    now: Zoned,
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

fn display_button(cx: &App) -> AnyElement {
    let theme = cx.theme();
    let label = "Display preferences";
    icon_button(
        (SIDEBAR_DISPLAY, label),
        Icon::Sliders,
        theme.colors.foreground_muted,
        Place::Section,
        Sizing::Pointer,
        theme,
    )
    .tooltip(Tooltip::new(label, Side::Bottom))
    // Its icon ends where those of the rows below end.
    .mr(px(-12.))
    .into_any_element()
}

impl Render for ListView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look {
            sizes: Sizes::new(window, cx),
            now: (self.clock)(cx),
        };
        if look.sizes.shows_all {
            self.tick = None;
        } else {
            self.follow_time(&look, cx);
        }
        let mut parts = self.parts(&look, cx);
        if let Some(at) = parts.opened {
            self.opened = None;
            // Its rows have no places before they are drawn.
            cx.defer_in(window, move |view, _, cx| {
                if view.reveal(at) {
                    cx.notify();
                }
            });
        }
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
            .child(
                column()
                    .named(names::LIST)
                    .size_full()
                    .px(LIST_PADDING)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(parts.parts),
            )
            .when(!look.sizes.is_touch(), |list| list.child(scrim))
    }
}
