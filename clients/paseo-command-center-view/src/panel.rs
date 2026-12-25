//! The panel in the middle of a wide window.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, Context, Div, Focusable, FontWeight, KeyDownEvent, MouseButton,
    Pixels, Role, SharedString, Stateful, Window, canvas, div, px, relative,
};
use paseo_command_center::{Archived, Line, Row, Tab, Title};
use paseo_text_match::Search;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::Named;
use paseo_ui::overlay::ease_out_cubic;
use paseo_ui::pointer::Pointer;
use paseo_ui::scroller::sideways;
use paseo_ui::segments::{Pill, pills};
use paseo_ui::shell::{FocusNext, FocusPrevious};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_ui::tight::tight;

use crate::row::{Drawing, Room, SMALL_BUTTON};
use crate::view::{Bar, Open};
use crate::{CenterEvent, CenterView, Looks, names, waiting};

const FADE: Duration = Duration::from_millis(250);
/// How dark the rest of the window gets.
const SHADE: f32 = 0.5;
const SEARCHING_ARCHIVED: &str = "Searching archived…";
const SEARCHING_FILES: &str = "Searching files...";

/// What is below the rows, or in their place.
struct Notes {
    /// Shapes of rows, because the archive has not answered yet.
    shows_shapes: bool,
    is_searching_archive: bool,
}

impl<T: Looks> CenterView<T> {
    fn notes(&self) -> Notes {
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

    fn header(&self, notes: &Notes, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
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
            .child(div().size(icon::SM).flex_none().children(searching))
    }

    fn bar(&self, open: &Open<T>, window: &Window, cx: &Context<Self>) -> Div {
        let bar = div().flex_none().pt_2().pb_3();
        match &open.bar {
            Bar::Tabs(selected) => {
                let tabs = Tab::ALL.map(|tab| Pill {
                    name: names::tab(tab),
                    label: match tab {
                        Tab::All => "All",
                        Tab::Workspaces => "Workspaces",
                        Tab::Archived => "Archived",
                        Tab::Actions => "Actions",
                    },
                    is_selected: tab == *selected,
                    on_choose: Box::new(cx.listener(move |view, _, window, cx| {
                        view.show_tab(tab, window, cx);
                    })),
                });
                let pills = pills(tabs, Sizing::Pointer, window, cx).px_4();
                bar.child(sideways(
                    div().named(names::TABS).overflow_x_scroll().child(pills),
                ))
            }
            Bar::Sublist { title, .. } => bar.child(
                div()
                    .named(names::SUBLIST)
                    .h(SMALL_BUTTON)
                    .px_4()
                    .flex()
                    .items_center()
                    .child(Self::back(title.clone(), window, cx)),
            ),
        }
    }

    fn back(title: SharedString, window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let foreground = theme.colors.foreground;
        let arrow = Icon::ArrowLeft
            .draw(icon::XS, Sizing::Pointer)
            .text_color(theme.colors.foreground_muted)
            .group_hover("back", move |arrow| arrow.text_color(foreground));
        let button = div()
            .named(names::BACK)
            .group("back")
            .role(Role::Button)
            .aria_label(title.clone())
            .h(SMALL_BUTTON)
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

    fn results(
        &self,
        open: &Open<T>,
        notes: &Notes,
        drawing: &Drawing<'_, T>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let chooser = &open.center.chooser;
        let (list, top) = (chooser.list(), -open.scroll.offset().y);
        // Before it is known, as many as the window has room for.
        let room = open.height.unwrap_or(window.viewport_size().height);
        let places = list.offsets().windows(2);
        let lines = list.lines().iter().zip(places).filter_map(|(line, place)| {
            let (start, end) = (px(place[0]), px(place[1]));
            let is_seen = end > top && start < top + room;
            let place = || div().absolute().top(start).left_0().w_full();
            is_seen.then(|| match line {
                Line::Title {
                    title, has_divider, ..
                } => place()
                    .h(end - start)
                    .child(section(title.as_ref(), *has_divider, theme)),
                Line::Row(row) => {
                    let room = Room {
                        height: end - start,
                        seen: end.min(top + room) - start,
                        is_last: end >= top + room,
                    };
                    place().child(Self::pressed(row, room, drawing, cx))
                }
            })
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
        let by_hand = |view: &mut Self| {
            if let Some(open) = &mut view.open {
                open.center.chooser.scroll_by_hand();
            }
        };
        let rows = match list.lines() {
            [] => self.nothing(notes, window, cx),
            _ => rows,
        };
        let scrolls = div()
            .named(names::RESULTS)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&open.scroll)
            .on_scroll(cx.listener(move |view, _, _, _| by_hand(view)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _, _, _| by_hand(view)),
            )
            .child(rows)
            .children(self.footer(notes, window, cx));
        div()
            .id("results")
            .relative()
            .flex_1()
            .min_h_0()
            .child(measure.absolute().size_full())
            .child(scrolls)
    }

    fn pressed(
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
    fn nothing(&self, notes: &Notes, window: &Window, cx: &App) -> Div {
        let theme = cx.theme();
        if notes.shows_shapes {
            let height = Self::metrics(window, cx).two_lines;
            return div().child(waiting::rows(px(height), theme));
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

    /// Below all rows, so that none of them moves.
    fn footer(&self, notes: &Notes, window: &Window, cx: &App) -> Vec<Stateful<Div>> {
        let theme = cx.theme();
        let is_typed = self.typed().is_some_and(|typed| !typed.trim().is_empty());
        let searching = (self.contents.waits.archive && is_typed).then(|| {
            small_text(theme)
                .named(names::FOOTER)
                .py_2()
                .child(SEARCHING_ARCHIVED)
        });
        debug_assert!(!notes.shows_shapes || searching.is_none());
        let error = self.contents.error.as_ref().map(|error| {
            div()
                .named(names::ERROR)
                .px_4()
                .py_3()
                .text_size(theme.font_sizes.base)
                .line_height(lines(window).0)
                .text_color(theme.colors.signals.status_danger)
                .child(format!("Error: {error}"))
        });
        searching.into_iter().chain(error).collect()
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

    fn draw(&self, open: &Open<T>, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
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
            theme,
        };
        let notes = self.notes();
        div()
            .named(names::PANEL)
            .role(Role::Dialog)
            .aria_label("Command center")
            .track_focus(&self.focus)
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
            .bg(theme.colors.surface0)
            .shadow(vec![theme.shadows.lg.cast()])
            .child(self.header(&notes, window, cx))
            .child(self.bar(open, window, cx))
            .child(self.results(open, &notes, &drawing, window, cx))
    }

    /// The times on the rows that can be seen.
    fn times(open: &Open<T>, room: Pixels) -> Vec<i64> {
        let list = open.center.chooser.list();
        let top = -f32::from(open.scroll.offset().y);
        let bottom = top + f32::from(open.height.unwrap_or(room));
        let places = list.offsets().windows(2);
        let seen = list.lines().iter().zip(places);
        let seen = seen.filter(|(_, place)| place[1] > top && place[0] < bottom);
        seen.filter_map(|(line, _)| match line {
            Line::Row(Row::Workspace(hit) | Row::Archived(Archived::Workspace(hit))) => {
                hit.workspace.active_at
            }
            Line::Row(Row::Archived(Archived::Agent(agent))) => Some(agent.archived_at),
            _ => None,
        })
        .collect()
    }
}

/// The title of a section, at the bottom of its place, and a line that parts it from the one before.
fn section(title: Option<&Title>, has_divider: bool, theme: &Theme) -> Div {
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

fn small_text(theme: &Theme) -> Div {
    let line = (16. * (f32::from(theme.font_sizes.base) / 14.).max(1.)).round();
    div()
        .px_4()
        .text_size(theme.font_sizes.sm)
        .line_height(px(line))
        .text_color(theme.colors.foreground_muted)
}

impl<T: Looks> Render for CenterView<T> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.measure(window, cx);
        let Some(open) = &mut self.open else {
            return div().into_any_element();
        };
        let scrolled = -open.scroll.offset().y;
        open.center.chooser.scroll(scrolled.into());
        let times = Self::times(open, window.viewport_size().height);
        let now = (self.clock)(cx);
        self.follow_time(times.into_iter(), &now, cx);
        let view = cx.entity();
        window.defer(cx, move |_, cx| view.update(cx, Self::look_ahead));
        let Some(open) = &self.open else {
            return div().into_any_element();
        };
        let backdrop = div()
            .named(names::BACKDROP)
            .absolute()
            .size_full()
            .bg(gpui::black().opacity(SHADE))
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
                    .child(self.draw(open, window, cx)),
            )
            .with_animation(("command-center", self.count), fade, |all, part| {
                all.opacity(part)
            })
            .into_any_element()
    }
}
