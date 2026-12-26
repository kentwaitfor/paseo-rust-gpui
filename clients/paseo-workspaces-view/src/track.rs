//! What floats above the message box of an agent: what it runs in the background, the way back to
//! the agent that started it, the tasks and the subagents that it has itself, and how many lines
//! changed in its workspace.
//!
//! The original has more there, such as heartbeats.

mod background;
mod rows;
mod tasks;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Context, Div, Entity, EventEmitter, Pixels, ScrollHandle,
    SharedString, Stateful, Subscription, Window, div, linear_color_stop, linear_gradient, px,
    size,
};
use jiff::Zoned;
use paseo_client::background_work::Wish;
use paseo_client::chat::Task;
use paseo_ui::control::{Control, Ring};
use paseo_ui::host_badge::HostBadge;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Menu, MenuEvent, Opens};
use paseo_ui::names::{Name, Named};
use paseo_ui::pill::{self, pill};
use paseo_ui::theme::{ActiveTheme, icon};
use paseo_ui::tight::tight;
use paseo_workspaces::subagents::{Child, Part, Row, summary};
use paseo_workspaces::{Elsewhere, HostId, State};

use crate::card::changed_lines;
use crate::sizes::Sizes;
use crate::{mark, names};

pub use background::Background;

const BESIDE: Pixels = px(16.);
const SHADE: Pixels = px(24.);

/// Tells the time where the user is.
type Clock = Rc<dyn Fn(&App) -> Zoned>;

/// What there is to see.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    /// `None` if nothing runs there.
    pub background: Option<Background>,
    /// The agent that started this one.
    pub starter: Option<Starter>,
    /// What it has set itself to do.
    pub tasks: Vec<Task>,
    pub rows: Vec<TrackRow>,
    /// Whether the daemon can let a subagent stand for itself.
    pub detaches: bool,
    /// How many could not be archived when all that are done were meant to be.
    pub failed: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Starter {
    /// `None` until it has a name of its own.
    pub label: Option<String>,
    /// `None` if it is not known.
    pub state: Option<State>,
}

/// Another daemon than that of the agent which started a subagent.
#[derive(Debug, Clone, PartialEq)]
pub struct OtherHost {
    pub id: HostId,
    pub label: SharedString,
    pub badge: HostBadge,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackRow {
    pub row: Row,
    /// Below its name.
    pub facts: Option<String>,
    /// Only if it works in another workspace.
    pub elsewhere: Option<Elsewhere>,
    /// Only if it is on another daemon.
    pub other_host: Option<OtherHost>,
}

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackEvent {
    Background(Wish),
    OpenStarter,
    Open(Child),
    Detach(Child),
    Archive(Child),
    /// All that are done.
    ArchiveFinished,
    OpenPage(String),
}

/// The user wants to see what changed in the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenChanges;

/// What was in the place of the list of subagents is not there any more, because the list closed or
/// the subagent is gone. Nothing tells it after [`TrackView::show_page`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageClosed(pub Child);

pub struct TrackView {
    track: Track,
    /// How many lines are new and gone, if any are.
    changed: Option<(u64, u64)>,
    clock: Clock,
    background: Entity<Menu<TrackEvent>>,
    tasks: Entity<Menu<TrackEvent>>,
    subagents: Entity<Menu<TrackEvent>>,
    /// Those that open in the place of their list on a phone.
    in_place: Vec<Child>,
    /// The one that is there now.
    page: Option<Child>,
    scroll: ScrollHandle,
    _menus: [[Subscription; 2]; 3],
}

impl EventEmitter<TrackEvent> for TrackView {}

impl EventEmitter<OpenChanges> for TrackView {}

impl EventEmitter<PageClosed> for TrackView {}

impl TrackView {
    pub fn new(clock: impl Fn(&App) -> Zoned + 'static, cx: &mut Context<Self>) -> Self {
        let background = panel(names::BACKGROUND_PANEL, background::TITLE, cx);
        let tasks = panel(names::TASKS_PANEL, "Tasks", cx);
        let subagents = panel(names::SUBAGENTS_PANEL, "Subagents", cx);
        Self {
            _menus: [&background, &tasks, &subagents].map(|menu| {
                [
                    cx.subscribe(
                        menu,
                        |view, _, event: &MenuEvent<TrackEvent>, cx| match event {
                            MenuEvent::Chosen(what) => cx.emit(what.clone()),
                            MenuEvent::Closed => view.page_closed(cx),
                            MenuEvent::Opened => {}
                        },
                    ),
                    cx.observe(menu, |_, _, cx| cx.notify()),
                ]
            }),
            track: Track::default(),
            changed: None,
            clock: Rc::new(clock),
            background,
            tasks,
            subagents,
            in_place: vec![],
            page: None,
            scroll: ScrollHandle::new(),
        }
    }

    /// Closes the list that is open.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for menu in [&self.background, &self.tasks, &self.subagents] {
            menu.update(cx, |menu, cx| menu.close(window, cx));
        }
    }

    pub fn show(&mut self, track: Track, window: &mut Window, cx: &mut Context<Self>) {
        if self.track == track {
            return;
        }
        self.track = track;
        let is_gone = |page: &Child| !self.track.rows.iter().any(|row| row.row.child == *page);
        if self.page.as_ref().is_some_and(is_gone) {
            self.subagents
                .update(cx, |menu, cx| menu.show_page(None, cx));
            self.page_closed(cx);
        }
        let background = self.track.background.as_ref();
        let background = background.map_or(vec![], |own| background::entries(own, &self.clock, cx));
        let tasks = tasks::entries(&self.track.tasks);
        let subagents = rows::entries(&self.track, &self.in_place, cx);
        for (menu, entries) in [
            (&self.background, background),
            (&self.tasks, tasks),
            (&self.subagents, subagents),
        ] {
            menu.update(cx, |menu, cx| {
                let is_empty = entries.is_empty();
                menu.show(entries, cx);
                if is_empty {
                    menu.close(window, cx);
                }
            });
        }
        cx.notify();
    }

    /// These do not close the list when they are chosen, because their [`TrackEvent::Open`] is
    /// answered with [`TrackView::show_page`]. Only a phone has them.
    pub fn open_in_place(&mut self, children: Vec<Child>, cx: &mut Context<Self>) {
        if self.in_place != children {
            self.in_place = children;
            let entries = rows::entries(&self.track, &self.in_place, cx);
            self.subagents.update(cx, |menu, cx| menu.show(entries, cx));
        }
    }

    /// Shows a subagent in the sheet of the list, or the list again. It closes with
    /// [`TrackView::close`].
    pub fn show_page(&mut self, page: Option<(Child, AnyView)>, cx: &mut Context<Self>) {
        let (child, view) = page.unzip();
        self.page = child;
        self.subagents
            .update(cx, |menu, cx| menu.show_page(view, cx));
    }

    fn page_closed(&mut self, cx: &mut Context<Self>) {
        if let Some(child) = self.page.take() {
            cx.emit(PageClosed(child));
        }
    }

    /// How many lines are new and gone in the workspace. A press on them comes as [`OpenChanges`].
    pub fn show_changes(&mut self, lines: Option<(u64, u64)>, cx: &mut Context<Self>) {
        let changed = lines.filter(|lines| *lines != (0, 0));
        if self.changed != changed {
            self.changed = changed;
            cx.notify();
        }
    }

    fn draw_changes(&self, window: &Window, cx: &Context<Self>) -> Option<Control> {
        let named = (names::CHANGED_LINES, "Open Changes tab");
        let button = pill(named, false, window, cx).child(changed_lines(self.changed?, cx.theme()));
        let button = Control::new(names::CHANGED_LINES, button, Ring::Around(pill::RADIUS));
        let press = cx.listener(|_, _, _, cx| cx.emit(OpenChanges));
        Some(button.on_click(Box::new(press)))
    }

    fn draw_starter(&self, starter: &Starter, window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let name = names::STARTER;
        let group = SharedString::from(name.as_str().to_owned());
        let (muted, bright) = (theme.colors.foreground_muted, theme.colors.foreground);
        let label = starter.label.clone();
        let label = label.unwrap_or_else(|| "Back to parent".into());
        let is_compact = Sizes::new(window, cx).is_compact;
        let chevron = Icon::ChevronLeft
            .draw(icon::SM, Sizing::Pointer)
            .text_color(muted)
            .group_hover(group.clone(), move |icon| icon.text_color(bright));
        let button = pill(
            (name.clone(), format!("Back to {label}")),
            false,
            window,
            cx,
        );
        let button = button
            .group(group.clone())
            .gap(px(6.))
            .pl_2()
            .child(chevron)
            .children(starter.state.map(|state| mark::plain(state, theme)))
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .max_w(if is_compact { px(140.) } else { px(240.) })
                    .group_hover(group, move |label| label.text_color(bright))
                    .child(tight(label).shortens()),
            );
        Control::new(name, button, Ring::Around(pill::RADIUS)).on_click(Box::new(cx.listener(
            |_, _, _, cx| {
                cx.emit(TrackEvent::OpenStarter);
            },
        )))
    }

    fn draw_subagents(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        if self.track.rows.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let rows: Vec<_> = self.track.rows.iter().map(|row| row.row.clone()).collect();
        let parts = summary(&rows);
        let says: Vec<_> = parts.iter().map(|part| &*part.text).collect();
        let draw = |(at, part): (usize, &Part)| {
            div()
                .named(names::subagents_part(at))
                .flex()
                .items_center()
                .gap_2()
                .children(part.state.map(|state| mark::plain(state, theme)))
                .child(tight(part.text.clone()))
        };
        let label = says.join(", ");
        let parts = parts.iter().enumerate().map(draw).collect();
        Some(opener(
            (names::SUBAGENTS, label),
            parts,
            &self.subagents,
            window,
            cx,
        ))
    }

    fn draw_tasks(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let label = tasks::summary(&self.track.tasks)?;
        let part = div().named(names::TASKS_PART).child(tight(label.clone()));
        Some(opener(
            (names::TASKS, label),
            vec![part],
            &self.tasks,
            window,
            cx,
        ))
    }

    fn draw_background(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let background = self.track.background.as_ref()?;
        let label = background.summary();
        let mark = background.state.map(|state| mark::plain(state, cx.theme()));
        let part = div()
            .named(names::BACKGROUND_PART)
            .flex()
            .items_center()
            .gap_2()
            .children(mark)
            .child(tight(label.clone()));
        Some(opener(
            (names::BACKGROUND, label),
            vec![part],
            &self.background,
            window,
            cx,
        ))
    }

    /// It shows that there is more on this side.
    fn draw_shade(&self, is_left: bool, cx: &App) -> Option<AnyElement> {
        let (at, most) = (-self.scroll.offset().x, self.scroll.max_offset().x);
        let is_needed = if is_left {
            at > px(1.)
        } else {
            at < most - px(1.)
        };
        let color = cx.theme().colors.surface0;
        let shade = linear_gradient(
            if is_left { 90. } else { 270. },
            linear_color_stop(color, 0.),
            linear_color_stop(color.alpha(0.), 1.),
        );
        let place = div().absolute().top_0().bottom_0().w(SHADE).bg(shade);
        is_needed.then(|| {
            if is_left {
                place.left_0()
            } else {
                place.right_0()
            }
            .into_any_element()
        })
    }
}

impl Render for TrackView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_compact = Sizes::new(window, cx).is_compact;
        let background = self.draw_background(window, cx);
        let starter = self.track.starter.as_ref();
        let starter = starter.map(|starter| self.draw_starter(starter, window, cx));
        let subagents = self.draw_subagents(window, cx);
        let tasks = self.draw_tasks(window, cx);
        let changes = self.draw_changes(window, cx);
        let is_empty = self.track.background.is_none() && starter.is_none();
        if is_empty && tasks.is_none() && subagents.is_none() && changes.is_none() {
            return div().into_any_element();
        }
        // It is only as wide as what is in it, so that the chat can be reached beside it.
        let row = div()
            .named(names::TRACK)
            .max_w_full()
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .items_center()
            .gap_1()
            .children(background)
            .children(starter)
            .children(tasks)
            .children(subagents)
            .children(changes);
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .px(BESIDE)
            .pb(pill::below(is_compact))
            .flex()
            .justify_center()
            .child(
                div()
                    .relative()
                    .w_full()
                    .max_w(cx.theme().content_width)
                    .flex()
                    .child(row)
                    .children(self.draw_shade(true, cx))
                    .children(self.draw_shade(false, cx)),
            )
            .into_any_element()
    }
}

/// A list that opens from its button, or as a sheet on a phone.
fn panel(name: Name, title: &'static str, cx: &mut App) -> Entity<Menu<TrackEvent>> {
    cx.new(|cx| {
        Menu::new(name, Opens::Above, cx)
            .distance(px(12.))
            .least_width(px(280.))
            .most(size(px(620.), px(440.)))
            .sheet_on_phones(Some(title.into()))
    })
}

/// The button of such a list, with the list.
fn opener(
    (name, label): (Name, String),
    parts: Vec<Stateful<Div>>,
    menu: &Entity<Menu<TrackEvent>>,
    window: &Window,
    cx: &App,
) -> Div {
    let is_open = menu.read(cx).is_open();
    let button = pill((name.clone(), label), is_open, window, cx)
        .aria_expanded(is_open)
        .gap_4()
        .children(parts);
    let opened = menu.clone();
    let button = Control::new(name, button, Ring::Around(pill::RADIUS)).on_click(Box::new(
        move |_, window, cx| opened.update(cx, |menu, cx| menu.toggle(window, cx)),
    ));
    // The menu is beside the button, so that a press in it is none on the button.
    div()
        .relative()
        .flex_none()
        .child(button)
        .child(menu.clone())
}

/// What a row is called until it has a name.
fn label(row: &Row) -> SharedString {
    row.label
        .clone()
        .map_or("Loading...".into(), SharedString::from)
}

fn row_name(kind: &str, row: &Row) -> Name {
    Name::of(kind, row.child.id())
}
