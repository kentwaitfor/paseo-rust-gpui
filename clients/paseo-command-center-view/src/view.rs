//! The command center from when it opens until it closes, and what the user does in it.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Keystroke, Pixels, ScrollHandle, SharedString,
    Subscription, Task, Window, point, px,
};
use jiff::Zoned;
use paseo_client::chat::Time;
use paseo_command_center::{
    Archived, Center, Did, Direction, Expected, Key, List, Metrics, Page, Row, SublistName, Tab,
    View,
};
use paseo_shortcuts::{Platform, Shortcuts};
use paseo_ui::layout::Viewport;
use paseo_ui::overlay::{Overlay, focus_beside};
use paseo_ui::text_field::{Help, Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces_view::{ago, until};

use crate::{Contents, Looks, names};

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CenterEvent<T: Looks> {
    /// Something else is typed or open. The contents have to follow.
    Changed,
    /// The end of the list comes into view.
    WantsMore {
        /// Whether that is also the end of the archived agents of the open workspace.
        with_agents: bool,
    },
    Unarchive(Archived<T>),
    /// This was chosen, and the command center is closed.
    Takes(Row<T>),
}

/// It covers the window while it is open, and draws nothing else before.
///
/// Whoever has it opens it, and tells it what there is with [`Self::show`].
pub struct CenterView<T: Looks> {
    pub(crate) contents: Contents<T>,
    pub(crate) shortcuts: Entity<Shortcuts>,
    pub(crate) platform: Platform,
    pub(crate) field: Entity<TextField>,
    pub(crate) focus: FocusHandle,
    focus_before: Option<FocusHandle>,
    pub(crate) open: Option<Open<T>>,
    /// How often it was open.
    pub(crate) count: usize,
    /// Draws it again when a time in it changes, and when that is.
    tick: Option<(Time, Task<()>)>,
    pub(crate) clock: Rc<dyn Fn(&App) -> Zoned>,
    _subscriptions: [Subscription; 2],
}

pub(crate) struct Open<T: Looks> {
    pub(crate) center: Center<T>,
    pub(crate) bar: Bar,
    pub(crate) scroll: ScrollHandle,
    /// Of what one sees of the list. Not known before it was drawn.
    pub(crate) height: Option<Pixels>,
    metrics: Metrics,
    /// How high the list was when more of it was asked for.
    asked_at: Option<f32>,
    _overlay: Overlay,
}

/// What stands between the field and the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Bar {
    Tabs(Tab),
    Sublist {
        is_files: bool,
        title: SharedString,
        placeholder: SharedString,
    },
}

impl Bar {
    fn placeholder(&self) -> SharedString {
        match self {
            Self::Tabs(Tab::All) => "Search workspaces and actions...".into(),
            Self::Tabs(Tab::Workspaces) => "Search workspaces...".into(),
            Self::Tabs(Tab::Archived) => "Search archived...".into(),
            Self::Tabs(Tab::Actions) => "Search actions...".into(),
            Self::Sublist { placeholder, .. } => placeholder.clone(),
        }
    }
}

impl<T: Looks> EventEmitter<CenterEvent<T>> for CenterView<T> {}

impl<T: Looks> CenterView<T> {
    /// `clock` tells the time where the user is.
    pub fn new(
        shortcuts: Entity<Shortcuts>,
        platform: Platform,
        clock: impl Fn(&App) -> Zoned + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = cx.weak_entity();
        let field = cx.new(|cx| {
            let field = TextField::new(names::INPUT, "Search", Kind::Line, window, cx);
            field
                .clear_placeholder()
                .help(Help {
                    knows_words: false,
                    ..Help::default()
                })
                .on_key(move |key, window, cx| {
                    let hear = |view: &mut Self, cx: &mut Context<Self>| {
                        Self::key(key).is_some_and(|key| view.press(key, window, cx))
                    };
                    // The field is in the view, so the view is there.
                    view.update(cx, hear).unwrap_or(false)
                })
        });
        Self {
            _subscriptions: [
                cx.observe(&shortcuts, |_, _, cx| cx.notify()),
                cx.subscribe_in(&field, window, |view, _, event, window, cx| match event {
                    TextFieldEvent::Changed => view.type_text(window, cx),
                    // The Return key of a phone comes without a key.
                    TextFieldEvent::Return => {
                        view.press(Key::Enter, window, cx);
                    }
                    _ => {}
                }),
            ],
            contents: Contents::default(),
            shortcuts,
            platform,
            field,
            focus: cx.focus_handle(),
            focus_before: None,
            open: None,
            count: 0,
            tick: None,
            clock: Rc::new(clock),
        }
    }

    pub const fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// `None` while it is closed.
    pub fn typed(&self) -> Option<&str> {
        self.open.as_ref().map(|open| open.center.chooser.typed())
    }

    /// The tab that is open. `None` while a list of its own is, or nothing.
    pub fn tab(&self) -> Option<Tab> {
        match self.open.as_ref()?.bar {
            Bar::Tabs(tab) => Some(tab),
            Bar::Sublist { .. } => None,
        }
    }

    pub fn is_for_files(&self) -> bool {
        let bar = self.open.as_ref().map(|open| &open.bar);
        matches!(bar, Some(Bar::Sublist { is_files: true, .. }))
    }

    /// Tells it what there is now.
    pub fn show(&mut self, contents: Contents<T>, window: &mut Window, cx: &mut Context<Self>) {
        self.contents = contents;
        self.list_again(window, cx);
    }

    pub fn show_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.open {
            Some(open) => {
                let did = open.center.show_tab(tab);
                self.follow(did, window, cx);
            }
            None => self.start(tab.into(), window, cx),
        }
    }

    pub fn show_sublist(&mut self, name: SublistName, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.open {
            Some(open) => {
                let did = open.center.show_sublist(name);
                self.follow(did, window, cx);
            }
            None => self.start(name.into(), window, cx),
        }
    }

    /// Opens it with all archived agents of the open workspace.
    pub fn show_archived_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        self.start(Center::with_archived_agents(), window, cx);
    }

    fn start(&mut self, center: Center<T>, window: &mut Window, cx: &mut Context<Self>) {
        self.open = Some(Open {
            center,
            bar: Bar::Tabs(Tab::All),
            scroll: ScrollHandle::new(),
            height: None,
            metrics: Self::metrics(window, cx),
            asked_at: None,
            _overlay: Overlay::new(cx),
        });
        self.count += 1;
        self.focus_before = window.focused(cx);
        self.field.update(cx, |field, cx| {
            field.set_text("", window, cx);
            field.focus(window, cx);
        });
        self.list_again(window, cx);
        cx.emit(CenterEvent::Changed);
    }

    /// Without choosing anything.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.take().is_none() {
            return;
        }
        self.tick = None;
        if let Some(before) = self.focus_before.take()
            && self.focus.contains_focused(window, cx)
        {
            window.focus(&before, cx);
        }
        cx.notify();
    }

    pub(crate) fn metrics(window: &Window, cx: &App) -> Metrics {
        let area = window.viewport_size();
        let viewport = Viewport::new(area.width.into(), area.height.into());
        Metrics::new(cx.theme().font_sizes.base.into(), viewport.is_compact())
    }

    pub(crate) fn key(key: &Keystroke) -> Option<Key> {
        Some(match &*key.key {
            "escape" => Key::Escape,
            "enter" => Key::Enter,
            "backspace" => Key::Backspace,
            "up" => Key::Up,
            "down" => Key::Down,
            _ => return None,
        })
    }

    /// False if the key is for something else.
    pub(crate) fn press(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(open) = &mut self.open else {
            return false;
        };
        let did = open.center.press(key, Direction::Down);
        self.follow(did, window, cx)
    }

    /// Tab goes through the tabs. In a list of its own there are none, so it goes to the button.
    pub(crate) fn tab_key(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let key = if backwards { Key::ShiftTab } else { Key::Tab };
        if !self.press(key, window, cx) {
            focus_beside(&self.focus, backwards, window, cx);
        }
    }

    fn type_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        open.center.chooser.type_text(self.field.read(cx).text());
        self.list_again(window, cx);
        cx.emit(CenterEvent::Changed);
    }

    /// Somebody clicked the row.
    pub(crate) fn take(&mut self, row: Row<T>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            let did = open.center.take(row);
            self.follow(did, window, cx);
        }
    }

    pub(crate) fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            let did = open.center.go_back();
            self.follow(did, window, cx);
        }
    }

    /// False if nothing was done.
    fn follow(&mut self, did: Did<T>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match did {
            Did::Nothing => return false,
            Did::Marked(to) => {
                self.scroll_to(to);
                cx.notify();
            }
            Did::Turned(to) => {
                self.scroll_to(to);
                let typed = self.typed().unwrap_or_default().to_owned();
                self.field.update(cx, |field, cx| {
                    if field.text() != typed {
                        field.set_text(&typed, window, cx);
                    }
                    field.focus(window, cx);
                });
                self.list_again(window, cx);
                cx.emit(CenterEvent::Changed);
            }
            Did::Closes => self.close(window, cx),
            Did::Takes(row) => {
                if !matches!(row, Row::Entry(_)) {
                    // The keyboard is for what opens now.
                    self.focus_before = None;
                }
                self.close(window, cx);
                cx.emit(CenterEvent::Takes(row));
            }
        }
        true
    }

    fn scroll_to(&self, to: Option<f32>) {
        if let (Some(open), Some(to)) = (&self.open, to) {
            open.scroll.set_offset(point(px(0.), px(-to)));
        }
    }

    /// Makes the list for what is there, typed and open now.
    fn list_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (contents, Some(open)) = (&self.contents, &mut self.open) else {
            return;
        };
        cx.notify();
        let center = &mut open.center;
        let page = center.page(&contents.entries);
        open.bar = match page {
            Page::Tab(tab) => Bar::Tabs(tab),
            Page::Sublist(list) => Bar::Sublist {
                is_files: list.name == SublistName::Files,
                title: list.title.clone().into(),
                placeholder: list.placeholder.clone().into(),
            },
        };
        let view = Self::listed(contents, center, page);
        let list = List::new(view.sections(), &open.metrics, Direction::Down);
        let expected = Self::expected(contents, &open.bar);
        let settled = center.chooser.show(list, expected);
        let placeholder = open.bar.placeholder();
        self.field.update(cx, |field, cx| {
            field.set_placeholder(placeholder, cx);
        });
        self.scroll_to(settled.scrolls_to);
        if let Some(row) = settled.takes {
            self.take(row, window, cx);
        }
    }

    fn listed<'a>(
        contents: &'a Contents<T>,
        center: &'a Center<T>,
        page: Page<'a, T>,
    ) -> View<'a, T> {
        View {
            page,
            typed: center.chooser.typed(),
            workspaces: &contents.workspaces,
            visits: &contents.visits,
            open: contents.open.as_ref(),
            shows_background: contents.shows_background,
            archived: &contents.archived,
            shows_all_archived_agents: center.shows_all_archived_agents(),
            latest_archived: &contents.latest_archived,
            entries: &contents.entries,
            files: &contents.files,
        }
    }

    fn expected(contents: &Contents<T>, bar: &Bar) -> Expected {
        let waits = contents.waits;
        match bar {
            Bar::Sublist { is_files: true, .. } if waits.files => Expected::Others,
            Bar::Tabs(Tab::All | Tab::Workspaces) if waits.workspaces => Expected::Any,
            Bar::Tabs(_) if waits.archive => Expected::More,
            _ => Expected::Nothing,
        }
    }

    /// Whether nothing found can still mean that something comes.
    pub(crate) fn is_waiting(&self) -> bool {
        let bar = self.open.as_ref().map(|open| &open.bar);
        bar.is_some_and(|bar| Self::expected(&self.contents, bar) != Expected::Nothing)
    }

    /// Text can get another size while it is open, and the window can.
    pub(crate) fn measure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let metrics = Self::metrics(window, cx);
        if let Some(open) = &mut self.open
            && open.metrics != metrics
        {
            open.metrics = metrics;
            self.list_again(window, cx);
        }
    }

    pub(crate) fn resize(&mut self, height: Pixels, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open
            && open.height != Some(height)
        {
            open.height = Some(height);
            let to = open.center.chooser.resize(height.into());
            self.scroll_to(to);
            cx.notify();
        }
    }

    /// Asks for more once when the end of the list is near.
    pub(crate) fn look_ahead(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        let Some(room) = open.height.map(f32::from) else {
            return;
        };
        let height = open.center.chooser.list().height();
        let rest = height + f32::from(open.scroll.offset().y) - room;
        if rest > room / 2. {
            open.asked_at = None;
        } else if open.asked_at != Some(height) {
            open.asked_at = Some(height);
            let page = open.center.page(&self.contents.entries);
            let is_archive = page == Page::Tab(Tab::Archived);
            let view = Self::listed(&self.contents, &open.center, page);
            let with_agents = !is_archive || view.lists_all_archived_agents();
            cx.emit(CenterEvent::WantsMore { with_agents });
        }
    }

    /// `times` are those that can be seen.
    pub(crate) fn follow_time(
        &mut self,
        times: impl Iterator<Item = i64>,
        now: &Zoned,
        cx: &Context<Self>,
    ) {
        let changes = times.filter_map(|time| ago(Time(time), now).1);
        let first = changes.min_by_key(|time| time.0);
        if self.tick.as_ref().map(|(due, _)| *due) == first {
            return;
        }
        self.tick = first.map(|due| {
            let timer = cx.background_executor().timer(until(due, now));
            let task = cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |view: &mut Self, cx| {
                    view.tick = None;
                    cx.notify();
                });
            });
            (due, task)
        });
    }
}
