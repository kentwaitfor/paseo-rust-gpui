//! The panel in the middle of a wide window.

use std::ops::Range;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, Context, Div, Focusable, FontWeight, KeyDownEvent, MouseButton,
    Pixels, Role, SharedString, Stateful, Window, canvas, div, point, px, relative,
};
use paseo_command_center::{Archived, Line, Row, Tab, Title};
use paseo_text_match::Search;
use paseo_ui::control::{Control, Ring};
use paseo_ui::curve::ease_out_cubic;
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::scroller::sideways;
use paseo_ui::segments::{Pill, pills, pills_in_line};
use paseo_ui::shell::{FocusNext, FocusPrevious};
use paseo_ui::shortcuts::COMMAND_CENTER;
use paseo_ui::system_view::{covers, shades};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_ui::tight::tight;

use crate::row::{Drawing, Room};
use crate::shape::small_button;
use crate::view::{Bar, Open};
use crate::{CenterEvent, CenterView, Contents, Looks, names, waiting};

const FADE: Duration = Duration::from_millis(250);
/// How dark the rest of the window gets.
const SHADE: f32 = 0.5;
/// Of a tab that comes into view.
const EDGE: Pixels = px(16.);
/// Above and below the note behind the rows.
const FOOTER_GAP: Pixels = px(8.);
const SEARCHING_ARCHIVED: &str = "Searching archived…";
const SEARCHING_FILES: &str = "Searching files...";

/// What is below the rows, or in their place.
pub(crate) struct Notes {
    /// Shapes of rows, because the archive has not answered yet.
    pub(crate) shows_shapes: bool,
    is_searching_archive: bool,
}

impl<T: Looks> CenterView<T> {
    pub(crate) fn notes(&self) -> Notes {
        let waits = self.contents.waits;
        let is_empty = self.typed().is_none_or(|typed| typed.trim().is_empty());
        let shows_shapes = self.tab() == Some(Tab::Archived)
            && is_empty
            && waits.archive_is_new
            && self.contents.error.is_none();
        Notes {
            shows_shapes,
            is_searching_archive: waits.archive && !shows_shapes,
        }
    }

    /// The ring that turns while something is searched, and its place.
    pub(crate) fn searching(&self, notes: &Notes, theme: &Theme) -> Div {
        let searching = if self.is_for_files() && self.contents.waits.files {
            Some(SEARCHING_FILES)
        } else {
            notes.is_searching_archive.then_some(SEARCHING_ARCHIVED)
        };
        let searching = searching.map(|label| {
            let ring = spinner(
                names::SEARCHING,
                SpinnerSize::Tiny,
                theme.colors.foreground_muted,
            );
            div()
                .id("searching")
                .role(Role::Status)
                .aria_label(label)
                .child(ring)
        });
        div().size(icon::SM).flex_none().children(searching)
    }

    fn header(&self, notes: &Notes, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let field = div()
            .flex_1()
            .min_w_0()
            .py_1()
            .text_size(theme.font_sizes.base)
            .line_height(lines(window).0)
            .text_color(theme.colors.foreground)
            .child(self.field.clone());
        div()
            .named(names::HEADER)
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(theme.colors.border)
            .child(field)
            .child(self.searching(notes, theme))
    }

    /// The tabs, or the way back from a list of its own.
    pub(crate) fn scope(open: &Open<T>, window: &Window, cx: &Context<Self>) -> Div {
        let shape = open.shape;
        let selected = match &open.bar {
            Bar::Tabs(selected) => *selected,
            Bar::Sublist { title, .. } => {
                let back = Self::back(title.clone(), shape.sizing, window, cx);
                let bar = div()
                    .named(names::SUBLIST)
                    .h(shape.small_button())
                    .px_4()
                    .flex()
                    .items_center()
                    .child(back);
                return div().child(bar);
            }
        };
        let tabs = Tab::ALL.map(|tab| Pill {
            name: names::tab(tab),
            label: match tab {
                Tab::All => "All",
                Tab::Workspaces => "Workspaces",
                Tab::Archived => "Archived",
                Tab::Actions => "Actions",
            },
            is_selected: tab == selected,
            on_choose: Box::new(cx.listener(move |view, _, window, cx| {
                view.show_tab(tab, window, cx);
            })),
        });
        let pills = match shape.full {
            Some(_) => pills_in_line(tabs, window, cx),
            None => pills(tabs, shape.sizing, window, cx),
        };
        let pills = pills
            .px_4()
            .named(names::TABS)
            .overflow_x_scroll()
            .track_scroll(&open.tabs);
        sideways(pills)
    }

    /// The tab that was opened comes into view, once it is known where it is.
    fn reveal_tab(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        let (true, Bar::Tabs(tab)) = (open.reveals_tab, &open.bar) else {
            return;
        };
        let index = Tab::ALL.iter().position(|own| own == tab);
        let Some(pill) = index.and_then(|index| open.tabs.bounds_for_item(index)) else {
            return;
        };
        open.reveals_tab = false;
        let (room, offset) = (open.tabs.bounds(), open.tabs.offset().x);
        // GPUI has added the offset already.
        let before = (pill.left() - EDGE - room.left()).min(px(0.));
        let after = (pill.right() + EDGE - room.right()).max(px(0.));
        let by = if before < px(0.) { before } else { after };
        let to = (offset - by).clamp(-open.tabs.max_offset().x, px(0.));
        if to != offset {
            open.tabs.set_offset(point(to, px(0.)));
            cx.notify();
        }
    }

    fn back(title: SharedString, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let foreground = theme.colors.foreground;
        let arrow = Icon::ArrowLeft
            .draw(icon::XS, sizing)
            .text_color(theme.colors.foreground_muted)
            .group_hover("back", move |arrow| arrow.text_color(foreground));
        let button = div()
            .named(names::BACK)
            .group("back")
            .role(Role::Button)
            .aria_label(title.clone())
            .h(small_button(sizing))
            // The arrow stands where the text of the rows begins.
            .ml(px(-13.))
            .px(px(13.))
            .flex()
            .items_center()
            .gap_2()
            .rounded(radius::FULL)
            .text_size(theme.font_sizes.sm)
            .line_height(lines(window).1)
            .font_weight(FontWeight::MEDIUM)
            .text_color(foreground)
            .active(|button| button.opacity(0.85))
            .child(arrow)
            .child(tight(title));
        let go_back = cx.listener(|view, _, window, cx| view.go_back(window, cx));
        Control::new(names::BACK, button, Ring::Around(radius::FULL)).on_click(Box::new(go_back))
    }

    /// The lines that can be seen, each with where it begins and ends.
    pub(crate) fn lines<'a>(
        open: &'a Open<T>,
        window: &Window,
    ) -> impl Iterator<Item = (&'a Line<T>, Range<Pixels>)> + use<'a, T> {
        let (list, seen) = (open.center.chooser.list(), open.seen(window));
        let places = list.offsets().windows(2);
        let lines = list.lines().iter().zip(places);
        let lines = lines.map(|(line, place)| (line, px(place[0])..px(place[1])));
        lines.filter(move |(_, place)| place.end > seen.start && place.start < seen.end)
    }

    /// All of the list, whatever is in it now.
    pub(crate) fn scrolling(open: &Open<T>, cx: &Context<Self>) -> Stateful<Div> {
        let by_hand = |view: &mut Self| {
            if let Some(open) = &mut view.open {
                open.center.chooser.scroll_by_hand();
            }
        };
        div()
            .named(names::RESULTS)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&open.scroll.handle)
            .on_scroll(cx.listener(move |view, _, _, _| by_hand(view)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _, _, _| by_hand(view)),
            )
    }

    fn results(
        &self,
        open: &Open<T>,
        notes: &Notes,
        drawing: &Drawing<'_, T>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let list = open.center.chooser.list();
        let end = open.seen(window).end;
        let lines = Self::lines(open, window).map(|(line, place)| {
            let height = place.end - place.start;
            let own = div().absolute().top(place.start).left_0().w_full();
            match line {
                Line::Title {
                    title, has_divider, ..
                } => own
                    .h(height)
                    .child(section(title.as_ref(), *has_divider, theme)),
                Line::Row(row) => {
                    let room = Room {
                        height,
                        seen: place.end.min(end) - place.start,
                        is_last: place.end >= end,
                    };
                    own.child(Self::pressed(row, room, drawing, cx))
                }
            }
        });
        let rows = div()
            .relative()
            .h(px(list.height()))
            .children(lines.collect::<Vec<_>>());
        let entity = cx.entity();
        let measure = canvas(
            move |bounds, window, cx| {
                let height = bounds.size.height;
                if entity.read(cx).open.as_ref().and_then(|open| open.height) != Some(height) {
                    window.defer(cx, move |_, cx| {
                        entity.update(cx, |view, cx| view.resize(height, cx));
                    });
                }
            },
            |_, (), _, _| (),
        );
        let rows = match list.lines() {
            [] => self.nothing(open, notes, window, cx),
            _ => rows,
        };
        let scrolls = Self::scrolling(open, cx)
            .child(rows)
            .children(self.searching_footer(open, theme))
            .children(self.error(window, theme));
        div()
            .id("results")
            .relative()
            .flex_1()
            .min_h_0()
            .child(measure.absolute().size_full())
            .child(scrolls)
    }

    pub(crate) fn pressed(
        row: &Row<T>,
        room: Room,
        drawing: &Drawing<'_, T>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let unarchive = match row {
            Row::Archived(archived) => {
                let button = drawing.unarchive(archived, &row.id());
                let is_running = drawing.contents.unarchiving.contains(&row.id());
                let archived = archived.clone();
                let press = cx.listener(move |_, _, _, cx| {
                    if !is_running {
                        cx.emit(CenterEvent::Unarchive(archived.clone()));
                    }
                });
                // The row below shall not feel it.
                let button = button.on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                });
                Some(button.on_click(press))
            }
            _ => None,
        };
        let taken = row.clone();
        let take = cx.listener(move |view, _, window, cx| view.take(taken.clone(), window, cx));
        drawing.row(row, room, unarchive).on_click(take)
    }

    /// In place of the rows.
    pub(crate) fn nothing(&self, open: &Open<T>, notes: &Notes, window: &Window, cx: &App) -> Div {
        let (shape, theme) = (open.shape, cx.theme());
        if notes.shows_shapes {
            let height = px(shape.metrics.two_lines);
            return div().child(waiting::rows(height, shape.sizing, theme));
        }
        if self.is_waiting() || self.contents.error.is_some() {
            return div();
        }
        let is_archive = self.tab() == Some(Tab::Archived)
            && self.typed().is_some_and(|typed| typed.trim().is_empty());
        div().child(
            div()
                .named(names::EMPTY)
                .px_4()
                .py_6()
                .text_center()
                .text_size(theme.font_sizes.base)
                .line_height(lines(window).0)
                .text_color(theme.colors.foreground_muted)
                .child(match is_archive {
                    true => "No archived workspaces",
                    false => "No matches",
                }),
        )
    }

    /// Behind all rows, so that none of them moves. With it comes how high it is.
    pub(crate) fn searching_footer(&self, open: &Open<T>, theme: &Theme) -> Option<Stateful<Div>> {
        let is_shown = Self::footer_height(&self.contents, open, theme) > px(0.);
        is_shown.then(|| {
            small_text(theme)
                .named(names::FOOTER)
                .py(FOOTER_GAP)
                .child(SEARCHING_ARCHIVED)
        })
    }

    pub(crate) fn footer_height(contents: &Contents<T>, open: &Open<T>, theme: &Theme) -> Pixels {
        let is_typed = !open.center.chooser.typed().trim().is_empty();
        match contents.waits.archive && is_typed {
            true => small_line(theme) + FOOTER_GAP * 2.,
            false => px(0.),
        }
    }

    pub(crate) fn error(&self, window: &Window, theme: &Theme) -> Option<Stateful<Div>> {
        let error = self.contents.error.as_ref()?;
        let error = div()
            .named(names::ERROR)
            .px_4()
            .py_3()
            .text_size(theme.font_sizes.base)
            .line_height(lines(window).0)
            .text_color(theme.colors.signals.status_danger)
            .child(format!("Error: {error}"));
        Some(error)
    }

    /// Keys that the field did not hear because it does not have the focus.
    fn hear_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.field.focus_handle(cx);
        if field.is_focused(window) {
            return;
        }
        let key = Self::key(&event.keystroke);
        // On the button of a list, Enter presses the button.
        let is_for_button = !self.focus.is_focused(window) && &*event.keystroke.key == "enter";
        if !is_for_button && key.is_some_and(|key| self.press(key, window, cx)) {
            cx.stop_propagation();
        }
    }

    /// Gives everything that a row needs to what draws them.
    pub(crate) fn with_drawing<R>(
        &self,
        open: &Open<T>,
        window: &Window,
        cx: &Context<Self>,
        draw: impl FnOnce(&Drawing<'_, T>) -> R,
    ) -> R {
        let chooser = &open.center.chooser;
        let shows_keys = !Pointer::of(cx).is_finger();
        let shortcuts = self.shortcuts.read(cx);
        let keys = |action| {
            let keys = shortcuts.keys_of(action, self.platform);
            let keys = keys.filter(|_| shows_keys);
            keys.map(|keys| keys.shown(self.platform.is_mac))
        };
        let drawing = Drawing {
            contents: &self.contents,
            search: Search::new(chooser.typed()),
            marked: chooser.marked(),
            hovers: chooser.marks_by_pointer(),
            now: (self.clock)(cx),
            keys: &keys,
            small_line: lines(window).1,
            sizing: open.shape.sizing,
            theme: cx.theme(),
        };
        draw(&drawing)
    }

    /// What is the same wherever it is.
    pub(crate) fn dialog(&self, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .named(names::PANEL)
            .role(Role::Dialog)
            .aria_label("Command center")
            .track_focus(&self.focus)
            .key_context(COMMAND_CENTER)
            .on_key_down(cx.listener(Self::hear_key))
            .on_action(cx.listener(|view, _: &FocusNext, window, cx| {
                view.tab_key(false, window, cx);
            }))
            .on_action(cx.listener(|view, _: &FocusPrevious, window, cx| {
                view.tab_key(true, window, cx);
            }))
            .on_mouse_move(cx.listener(|view, _, _, cx| {
                if let Some(open) = &mut view.open
                    && !open.center.chooser.marks_by_pointer()
                {
                    open.center.chooser.move_pointer();
                    cx.notify();
                }
            }))
            .occlude()
            .bg(cx.theme().colors.surface0)
    }

    fn panel(&self, open: &Open<T>, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let notes = self.notes();
        let results = |drawing: &Drawing<'_, T>| self.results(open, &notes, drawing, window, cx);
        let results = self.with_drawing(open, window, cx, results);
        self.dialog(cx)
            .w(px(640.))
            .h(px(560.))
            .max_w(relative(0.92))
            .max_h(relative(0.8))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(radius::LG)
            .border_1()
            .border_color(theme.colors.border)
            .shadow(vec![theme.shadows.lg.cast()])
            .child(covers(radius::LG))
            .child(self.header(&notes, window, cx))
            .child(Self::scope(open, window, cx).flex_none().pt_2().pb_3())
            .child(results)
    }

    /// The times on the rows that can be seen.
    fn times(open: &Open<T>, window: &Window) -> Vec<i64> {
        let times = Self::lines(open, window).filter_map(|(line, _)| match line {
            Line::Row(Row::Workspace(hit) | Row::Archived(Archived::Workspace(hit))) => {
                hit.workspace.active_at
            }
            Line::Row(Row::Archived(Archived::Agent(agent))) => Some(agent.archived_at),
            _ => None,
        });
        times.collect()
    }
}

/// The title of a section, at the bottom of its place, and a line that parts it from the one before.
pub(crate) fn section(title: Option<&Title>, has_divider: bool, theme: &Theme) -> Div {
    let title = title.map(|title| {
        let title: SharedString = match title {
            Title::RecentWorkspaces => "Recent workspaces".into(),
            Title::Workspaces => "Workspaces".into(),
            Title::RecentlyArchived => "Recently archived".into(),
            Title::Archived => "Archived".into(),
            Title::ArchivedWorkspaces => "Archived workspaces".into(),
            Title::MoreArchivedWorkspaces => "More archived workspaces".into(),
            Title::ArchivedAgents => "Archived agents".into(),
            Title::MoreArchivedAgents => "More archived agents".into(),
            Title::Files => "Files".into(),
            Title::Entries(name) => name.clone().into(),
        };
        small_text(theme).pb_2().child(title)
    });
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_end()
        .when(has_divider, |section| {
            section.child(div().flex_none().my_2().h_px().bg(theme.colors.border))
        })
        .children(title)
}

fn small_line(theme: &Theme) -> Pixels {
    px((16. * (f32::from(theme.font_sizes.base) / 14.).max(1.)).round())
}

fn small_text(theme: &Theme) -> Div {
    div()
        .px_4()
        .text_size(theme.font_sizes.sm)
        .line_height(small_line(theme))
        .text_color(theme.colors.foreground_muted)
}

impl<T: Looks> Render for CenterView<T> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let above = self.above_list(cx);
        self.measure(above, window, cx);
        let Some(open) = &mut self.open else {
            return div().into_any_element();
        };
        let scrolled = open.scroll.get();
        open.center.chooser.scroll(scrolled.into());
        let times = Self::times(open, window);
        let now = (self.clock)(cx);
        self.follow_time(times.into_iter(), &now, cx);
        let view = cx.entity();
        window.defer(cx, move |_, cx| {
            view.update(cx, |view, cx| {
                view.look_ahead(cx);
                view.reveal_tab(cx);
            });
        });
        let Some(open) = &self.open else {
            return div().into_any_element();
        };
        if let Some(full) = open.shape.full {
            return self.full(open, full, window, cx).into_any_element();
        }
        let backdrop = div()
            .named(names::BACKDROP)
            .absolute()
            .size_full()
            .bg(gpui::black().opacity(SHADE))
            .child(shades(SHADE))
            .on_click(cx.listener(|view, _, window, cx| view.close(window, cx)));
        let fade = Animation::new(FADE).with_easing(ease_out_cubic);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .child(backdrop)
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt_12()
                    .child(self.panel(open, window, cx)),
            )
            .with_animation(("command-center", self.count), fade, |all, part| {
                all.opacity(part)
            })
            .into_any_element()
    }
}
