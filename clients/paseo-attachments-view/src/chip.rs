//! One attachment in a single line: an icon or a small picture, the title, the type and, before the
//! message is sent, a button that removes it.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Role, Stateful, Window, div, px};
use paseo_attachments::Entry;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, radius};

use crate::lead::{self, Face};
use crate::names;

/// Whatever shows the attachments is as high as this.
pub(crate) const HEIGHT: Pixels = px(28.);
/// A long title is cut here, also where there is room.
const MOST: Pixels = px(260.);
const LEAD: Pixels = px(18.);
const LEAD_RADIUS: Pixels = px(3.);
const PADDING: Pixels = px(8.);
const GAP: Pixels = px(6.);
const REMOVE: Pixels = px(26.);
/// The button goes over the end of the rest.
const OVERLAP: Pixels = px(4.);
/// Between two chips.
pub(crate) const BETWEEN: Pixels = px(8.);

/// What a chip shows and does.
pub(crate) struct Chip<'a> {
    pub(crate) message: &'a str,
    pub(crate) entry: &'a Entry,
    /// It can be another one than the title of the entry.
    pub(crate) name: &'a str,
    pub(crate) face: &'a Face,
    /// `None` if there is nothing to open.
    pub(crate) open: Option<Press>,
    /// `None` if it can't be removed.
    pub(crate) remove: Option<Press>,
}

fn text_width(text: &str, size: Pixels, window: &Window) -> Pixels {
    let run = window.text_style().to_run(text.len());
    let texts = window.text_system();
    let line = texts.shape_line(text.to_owned().into(), size, &[run], None);
    line.width().ceil()
}

/// How wide the chips are if they have all the room that they want.
pub(crate) fn natural_width(
    entries: &[Entry],
    names: &[String],
    window: &Window,
    cx: &App,
) -> Pixels {
    let sizes = &cx.theme().font_sizes;
    let chips = entries.iter().zip(names).map(|(entry, name)| {
        let label = if entry.label.is_empty() {
            px(0.)
        } else {
            GAP + text_width(&entry.label, sizes.sm, window)
        };
        let after = if entry.remove_label.is_some() {
            REMOVE - OVERLAP
        } else {
            PADDING
        };
        let border = px(2.);
        let name = text_width(name, sizes.base, window);
        (border + PADDING + LEAD + GAP + name + label + after).min(MOST)
    });
    let gaps = BETWEEN * entries.len().saturating_sub(1) as f32;
    chips.fold(gaps, |all, chip| all + chip)
}

/// Phones cut the title in the middle, and browsers and desktops at the end.
fn cut(title: Div) -> Div {
    if cfg!(target_os = "ios") {
        title
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis_middle()
    } else {
        title.truncate()
    }
}

impl Chip<'_> {
    pub(crate) fn draw(self, sizing: Sizing, window: &Window, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let (colors, sizes) = (&theme.colors, &theme.font_sizes);
        let pressed = colors.surface2;
        let Self { message, entry, .. } = self;
        let title = cut(div().min_w_0())
            .text_size(sizes.base)
            .line_height(line_height(sizes.base, window))
            .text_color(colors.foreground)
            .child(self.name.to_owned());
        let label = (!entry.label.is_empty()).then(|| {
            div()
                .flex_none()
                .whitespace_nowrap()
                .text_size(sizes.sm)
                .line_height(line_height(sizes.sm, window))
                .text_color(colors.foreground_muted)
                .child(entry.label.clone())
        });
        let name = names::open(message, &entry.key);
        let body = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(entry.open_label.clone())
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(GAP)
            .pl(PADDING)
            .when(self.remove.is_none(), |body| body.pr(PADDING))
            .child(lead::draw(self.face, LEAD, LEAD_RADIUS, sizing, cx))
            .child(title)
            .children(label);
        let body = match self.open {
            Some(open) => {
                let body = body.cursor_pointer().active(move |style| style.bg(pressed));
                Control::new(name, body, Ring::Around(px(0.)))
                    .on_click(open)
                    .into_any_element()
            }
            None => body.into_any_element(),
        };
        let remove = self.remove.map(|remove| {
            let name = names::remove(message, &entry.key);
            let label = entry.remove_label.clone().unwrap_or_default();
            let button = div()
                .named(name.clone())
                .role(Role::Button)
                .aria_label(label)
                .flex_none()
                .size(REMOVE)
                .ml(-OVERLAP)
                .rounded(radius::BASE)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .active(move |style| style.bg(pressed))
                .child(
                    Icon::X
                        .draw(px(12.), sizing)
                        .text_color(colors.foreground_muted),
                );
            Control::new(name, button, Ring::Around(radius::BASE)).on_click(remove)
        });
        div()
            .named(names::chip(message, &entry.key))
            .min_w_0()
            .max_w(MOST)
            .h(HEIGHT)
            .flex()
            .items_center()
            .rounded(radius::MD)
            .border_1()
            .border_color(colors.border_accent)
            .bg(colors.surface1)
            .child(body)
            .children(remove)
    }
}
