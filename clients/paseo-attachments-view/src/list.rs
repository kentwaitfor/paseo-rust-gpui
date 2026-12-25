//! Every attachment in a row of its own, with all of its title.

use gpui::prelude::*;
use gpui::{App, Context, Div, Empty, Pixels, Role, Stateful, WeakEntity, Window, div, px};
use paseo_attachments::Entry;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::lead::{self, Face};
use crate::line::Line;
use crate::names;

const HEIGHT: Pixels = px(56.);
const LEAD: Pixels = px(36.);
const BORDER: Pixels = px(1.);
/// What the border leaves of it.
const INSIDE: Pixels = px(34.);
/// A finger can hit it.
const REMOVE: Pixels = px(44.);

/// What is in the box or the sheet that opens from the line.
pub(crate) struct List {
    line: WeakEntity<Line>,
}

impl List {
    pub(crate) fn new(line: WeakEntity<Line>, cx: &mut Context<Self>) -> Self {
        if let Some(line) = line.upgrade() {
            cx.observe(&line, |_, _, cx| cx.notify()).detach();
        }
        Self { line }
    }
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(line) = self.line.upgrade() else {
            return Empty.into_any_element();
        };
        let own = line.read(cx);
        let sizing = Line::sizing(window, cx);
        let rows = own.listed().enumerate().map(|(at, (entry, face, opens))| {
            let row = Row {
                message: own.message(),
                entry,
                face: &face,
                open: opens.then(|| Line::press_open(&line, &entry.key)),
                remove: Line::press_remove(&line, entry),
            };
            row.draw(at == 0, sizing, window, cx)
        });
        div()
            .named(names::list(own.message()))
            .children(rows.collect::<Vec<_>>())
            .into_any_element()
    }
}

struct Row<'a> {
    message: &'a str,
    entry: &'a Entry,
    face: &'a Face,
    open: Option<Press>,
    remove: Option<Press>,
}

impl Row<'_> {
    fn draw(self, is_first: bool, sizing: Sizing, window: &Window, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let (colors, sizes) = (&theme.colors, &theme.font_sizes);
        let pressed = colors.surface2;
        let Self { message, entry, .. } = self;
        let text = |size: Pixels| div().text_size(size).line_height(line_height(size, window));
        let below = entry.below();
        let below = (!below.is_empty()).then(|| {
            text(sizes.sm)
                .text_color(colors.foreground_muted)
                .child(below.to_owned())
        });
        let lead = div()
            .flex_none()
            .size(LEAD)
            .rounded(radius::MD)
            .border_1()
            .border_color(colors.border_accent)
            .bg(colors.surface2)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(lead::draw(
                self.face,
                INSIDE,
                radius::MD - BORDER,
                sizing,
                cx,
            ));
        let name = names::open_row(message, &entry.key);
        let body = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(entry.open_label.clone())
            .flex_1()
            .min_w_0()
            .min_h(HEIGHT)
            .flex()
            .items_center()
            .gap_3()
            .py(px(6.))
            .pl_6()
            .when(self.remove.is_none(), |body| body.pr_6())
            .child(lead)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        text(sizes.base)
                            .text_color(colors.foreground)
                            .child(entry.title.clone()),
                    )
                    .children(below),
            );
        let body = match self.open {
            Some(open) => {
                let body = body.cursor_pointer().active(move |style| style.bg(pressed));
                Control::new(name, body, Ring::Inside(px(0.)))
                    .on_click(open)
                    .into_any_element()
            }
            None => body.into_any_element(),
        };
        let remove = self.remove.map(|remove| {
            let name = names::remove_row(message, &entry.key);
            let label = entry.remove_label.clone().unwrap_or_default();
            let button = div()
                .named(name.clone())
                .role(Role::Button)
                .aria_label(label)
                .flex_none()
                .size(REMOVE)
                .mr_1()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .active(move |style| style.bg(pressed))
                .child(
                    Icon::X
                        .draw(icon::MD, sizing)
                        .text_color(colors.foreground_muted),
                );
            Control::new(name, button, Ring::Inside(px(0.))).on_click(remove)
        });
        div()
            .named(names::row(message, &entry.key))
            .min_h(HEIGHT)
            .flex()
            .items_center()
            .when(!is_first, |row| {
                row.border_t_1().border_color(colors.border)
            })
            .child(body)
            .children(remove)
    }
}
