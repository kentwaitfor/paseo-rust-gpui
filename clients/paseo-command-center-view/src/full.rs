//! The whole screen of a phone: the tabs on top, and the field at the bottom, over the list.

use gpui::prelude::*;
use gpui::{
    App, Background, Context, Div, Pixels, Role, Stateful, Window, canvas, div, linear_color_stop,
    linear_gradient, px, relative,
};
use paseo_command_center::Line;
use paseo_ui::button::{FLOATING, floating_button};
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::system_view::covers;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};

use crate::panel::{Notes, section};
use crate::row::{Drawing, Room};
use crate::shape::{BAR, Full, GAP};
use crate::view::Open;
use crate::{CenterView, Looks, names};

/// The rows can still be read through what is behind the field.
const SCRIM: f32 = 0.7;
/// Inside of the line around the field.
const SLOT: Pixels = px(46.);

impl<T: Looks> CenterView<T> {
    /// What stands above the list on a phone, or would if one could see it: the notes, and as much
    /// room as the keyboard takes, so that the last rows can still come down.
    pub(crate) fn above_list(&self, cx: &App) -> Pixels {
        let Some(open) = &self.open else {
            return px(0.);
        };
        let lift = open.shape.full.map_or(px(0.), |full| full.lift);
        let error = self.contents.error.is_some();
        let error = if error { self.error_height } else { px(0.) };
        lift + error + Self::footer_height(&self.contents, open, cx.theme())
    }

    pub(crate) fn full(
        &self,
        open: &Open<T>,
        full: Full,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let notes = self.notes();
        let list = |drawing: &Drawing<'_, T>| self.list_up(open, full, drawing, window, cx);
        let list = self.with_drawing(open, window, cx, list);
        let lifted = div()
            .absolute()
            .top(-full.lift)
            .left_0()
            .w_full()
            .h(full.height)
            .child(list)
            .child(self.floating(full, &notes, cx));
        self.dialog(cx)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .pt(full.top)
            .child(covers(px(0.)))
            .child(
                div()
                    .named(names::SCOPE_BAR)
                    .h(BAR)
                    .flex()
                    .flex_col()
                    .justify_center()
                    .child(Self::scope(open, window, cx)),
            )
            .child(
                div()
                    .relative()
                    .h(full.height)
                    .overflow_hidden()
                    .child(lifted),
            )
    }

    fn list_up(
        &self,
        open: &Open<T>,
        full: Full,
        drawing: &Drawing<'_, T>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let clearance = full.clearance();
        let lines = Self::lines(open, window).map(|(line, place)| {
            let height = place.end - place.start;
            let own = div().absolute().bottom(clearance + place.start);
            let own = own.left_0().w_full().h(height);
            match line {
                Line::Title {
                    title, has_divider, ..
                } => own.child(section(title.as_ref(), *has_divider, theme)),
                Line::Row(row) => {
                    let room = Room {
                        height,
                        seen: height,
                        is_last: false,
                    };
                    own.child(Self::pressed(row, room, drawing, cx))
                }
            }
        });
        let list = open.center.chooser.list();
        let at_end = |bottom: Pixels| div().absolute().bottom(bottom).left_0().w_full();
        let nothing = list.lines().is_empty().then(|| {
            let nothing = self.nothing(open, &self.notes(), window, cx);
            at_end(clearance).child(nothing)
        });
        let entity = cx.entity();
        let measure = canvas(
            move |bounds, window, cx| {
                let height = bounds.size.height;
                if entity.read(cx).error_height != height {
                    window.defer(cx, move |_, cx| {
                        entity.update(cx, |view, cx| {
                            view.error_height = height;
                            cx.notify();
                        });
                    });
                }
            },
            |_, (), _, _| (),
        );
        let error = self.error(window, theme);
        let error = error.map(|error| {
            div()
                .relative()
                .child(measure.absolute().size_full())
                .child(error)
        });
        let notes = at_end(clearance + px(list.height()))
            .children(error)
            .children(self.searching_footer(open, theme));
        let all = div()
            .relative()
            .h(open.whole().unwrap_or(full.height))
            .children(lines.collect::<Vec<_>>())
            .children(nothing)
            .child(notes);
        Self::scrolling(open, cx).child(all)
    }

    /// The field and the button beside it.
    fn floating(&self, full: Full, notes: &Notes, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let close = floating_button((names::CLOSE, "Close"), Icon::X, theme);
        let close = close.on_click(Box::new(
            cx.listener(|view, _, window, cx| view.close(window, cx)),
        ));
        let scrim = div()
            .absolute()
            .size_full()
            .opacity(SCRIM)
            .bg(fade_up(theme));
        div()
            .named(names::BAR)
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .h(full.clearance())
            .child(scrim)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .bottom(full.bottom + GAP)
                    .w_full()
                    .px_4()
                    .flex()
                    .items_center()
                    .gap(GAP)
                    .child(self.search_field(notes, cx))
                    .child(close),
            )
    }

    fn search_field(&self, notes: &Notes, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let slot = || {
            div()
                .size(SLOT)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
        };
        let glass = Icon::Search
            .draw(icon::TOUCH_LG, Sizing::Touch)
            .text_color(theme.colors.foreground_muted);
        let is_typed = self.typed().is_some_and(|typed| !typed.is_empty());
        let clear = is_typed.then(|| {
            let cross = Icon::X.draw_with(CROSS, icon::XS);
            let disc = div()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius::FULL)
                .bg(theme.colors.foreground_muted)
                .child(cross.text_color(theme.colors.surface2));
            let button = slot()
                .named(names::CLEAR)
                .role(Role::Button)
                .aria_label("Clear search")
                .child(disc);
            let press = cx.listener(|view, _, window, cx| view.clear(window, cx));
            Control::new(names::CLEAR, button, Ring::Inside(radius::FULL)).on_click(Box::new(press))
        });
        div()
            .named(names::FIELD)
            .occlude()
            .flex_1()
            .min_w_0()
            .h(FLOATING)
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(radius::FULL)
            .border_1()
            .border_color(theme.colors.border_accent)
            .bg(theme.colors.surface2)
            .child(slot().child(glass))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(theme.font_sizes.base)
                    .line_height(relative(1.4))
                    .text_color(theme.colors.foreground)
                    .child(self.field.clone()),
            )
            .child(self.searching(notes, theme))
            .child(slot().children(clear))
    }
}

/// Lines of 2 points in an icon that is drawn with 12, but made for 24.
const CROSS: f32 = 4.;

fn fade_up(theme: &Theme) -> Background {
    let color = theme.colors.surface0;
    linear_gradient(
        0.,
        linear_color_stop(color, 0.3),
        linear_color_stop(color.alpha(0.), 1.),
    )
}
