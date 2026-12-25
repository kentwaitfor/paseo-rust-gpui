//! What a tool call shows when it is open.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, FontStyle, FontWeight, Pixels, SharedString, Window, div, px, relative,
};
use paseo_chat::{Section, Told};
use paseo_content::markdown::prepare::Growth;
use paseo_ui::color::Color;
use paseo_ui::content::Lettering;
use paseo_ui::font;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, radius};

use crate::names;
use crate::scroll::{Capped, Sideways};
use crate::texts::{Letters, Lines, Shelf};

const PADDING: Pixels = px(12.);
/// Below a command or a change, and after its longest line.
const EXTRA_BELOW: Pixels = px(12.);
const EXTRA_AFTER: Pixels = px(16.);
const FIELD_LABEL: Pixels = px(120.);
/// How many texts a section can have.
const TEXTS: usize = 1 << 8;

/// Where they are.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Room {
    /// They get no higher and scroll then. If this is not set, what they are in scrolls.
    pub(crate) most: Option<Pixels>,
    /// Of the card whose lower end they fill.
    pub(crate) corner: Pixels,
    /// Whether they are all of a sheet. Sections have a line around them then.
    pub(crate) is_sheet: bool,
}

impl Room {
    /// In the card of a call.
    pub(crate) const CARD: Self = Self {
        most: Some(px(400.)),
        corner: px(7.),
        is_sheet: false,
    };
    /// Among other things that the user reads before saying yes.
    pub(crate) const APPROVAL: Self = Self {
        most: Some(px(200.)),
        corner: px(0.),
        is_sheet: false,
    };
    /// In a sheet of their own.
    pub(crate) const SHEET: Self = Self {
        most: None,
        corner: px(0.),
        is_sheet: true,
    };
}

/// Whose details they are.
pub(crate) struct Of {
    pub(crate) name: Name,
    pub(crate) shelf: Shelf,
    /// Of a thought, whose text comes at an even pace.
    pub(crate) growth: Option<Growth>,
}

pub(crate) fn details(of: &Of, told: &Told, room: Room, window: &Window, cx: &App) -> AnyElement {
    if told.sections.is_empty() {
        return if told.is_waiting {
            waiting(cx)
        } else {
            nothing(window, cx)
        };
    }
    let is_close = matches!(
        told.sections[0],
        Section::Command { .. }
            | Section::Change(_)
            | Section::Blank
            | Section::File {
                first_line: None,
                ..
            }
    );
    let sections = told.sections.iter().enumerate();
    let sections = sections.map(|(at, section)| {
        // GPUI does not cut the corners of what is inside.
        let is_last = at + 1 == told.sections.len();
        let corner = if is_last { room.corner } else { px(0.) };
        let drawn = draw(section, at, of, Room { corner, ..room }, window, cx);
        let lined = line_around(section, cx).filter(|_| room.is_sheet);
        div()
            .when_some(background(section, cx), |own, color| own.bg(color))
            .rounded_b(corner)
            .when_some(lined, |own, color| {
                own.border_1().border_color(color).rounded(radius::BASE)
            })
            .child(drawn)
    });
    let content = div()
        .flex()
        .flex_col()
        .gap(if is_close { px(8.) } else { px(16.) })
        .children(sections);
    let content = content.into_any_element();
    let name = names::details(&of.name);
    let Some(most) = room.most else {
        return div().named(name).child(content).into_any_element();
    };
    Capped {
        name,
        most,
        latest: None,
        content,
    }
    .into_any_element()
}

/// Around a section that stands for itself.
fn line_around(section: &Section, cx: &App) -> Option<Color> {
    let colors = &cx.theme().colors;
    match section {
        Section::File { .. } | Section::Code(_) | Section::Text(_) => Some(colors.border),
        _ => None,
    }
}

/// What lies behind all of a section.
fn background(section: &Section, cx: &App) -> Option<Color> {
    let colors = &cx.theme().colors;
    match section {
        Section::Command { .. } | Section::Change(_) => Some(colors.surface1),
        Section::File { .. } | Section::Code(_) | Section::Text(_) => Some(colors.surface2),
        _ => None,
    }
}

fn draw(
    section: &Section,
    at: usize,
    of: &Of,
    room: Room,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = &cx.theme().colors;
    let lined = |color| room.is_sheet.then_some(color);
    let Of {
        name,
        shelf,
        growth,
    } = of;
    let name = names::code(name, at);
    let part = at * TEXTS;
    let code = |lines| shelf.code(part, lines);
    let plain = |text: &String| Lines::Text(text.clone());
    match section {
        Section::Command { command, output } => {
            let lines = Lines::Command {
                command: command.clone(),
                output: output.clone(),
            };
            let content = div().p(PADDING).mr(EXTRA_AFTER).child(code(lines));
            div()
                .pb(EXTRA_BELOW)
                .child(sideways(name, content))
                .into_any_element()
        }
        Section::Change(edit) => {
            let there = |text: &Option<String>| text.clone().unwrap_or_default();
            let unified = edit.unified_diff.clone();
            let lines = Lines::Change {
                path: edit.file_path.clone(),
                unified: unified.filter(|text| !text.is_empty()),
                before: there(&edit.old_string),
                after: there(&edit.new_string),
            };
            let content = div().p(PADDING).mr(EXTRA_AFTER).child(code(lines));
            div()
                .when(room.is_sheet, |own| own.pb(EXTRA_BELOW))
                .child(sideways(name, content))
                .into_any_element()
        }
        Section::File {
            text,
            path,
            first_line,
        } => {
            let lines = Lines::File {
                text: text.clone(),
                path: path.clone(),
                first_line: first_line.map(|first| first.0 as i64),
            };
            padded(name, code(lines)).into_any_element()
        }
        Section::Code(text) => padded(name, code(plain(text))).into_any_element(),
        Section::Lines(text) => code(plain(text)).into_any_element(),
        Section::Text(text) => div()
            .p(PADDING)
            .child({
                let lettering = Lettering {
                    size: cx.theme().font_sizes.base,
                    line_height: px(22.),
                    color: colors.foreground,
                };
                let text = shelf.letters(part, text, lettering);
                match growth {
                    Some(growth) => text.paced(*growth),
                    None => text,
                }
            })
            .into_any_element(),
        Section::Value { title, text } => div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(colors.border)
                    .text_size(cx.theme().font_sizes.base)
                    .line_height(font::line_height(cx.theme().font_sizes.base, window))
                    .text_color(colors.foreground_muted)
                    .child(*title),
            )
            .child(framed(
                name,
                code(plain(text)),
                room.corner,
                lined(colors.border),
                cx,
            ))
            .into_any_element(),
        Section::Prose { title, text } => {
            let size = cx.theme().font_sizes.content;
            let lettering = Lettering {
                size,
                line_height: (size * 1.5).round(),
                color: colors.foreground,
            };
            let text = shelf.letters(part, text, lettering);
            titled(title, text, window, cx).into_any_element()
        }
        Section::Fields { title, fields } => {
            let size = cx.theme().font_sizes.base;
            let lettering = Lettering {
                size,
                line_height: (size * 1.5).round(),
                color: colors.foreground,
            };
            let fields = fields.iter().enumerate().map(|(nth, (label, value))| {
                let value = shelf.letters(part + nth, value, lettering);
                field(label, value, lettering, cx)
            });
            let fields = div().flex().flex_col().gap_3().children(fields);
            titled(title, fields, window, cx).into_any_element()
        }
        Section::Blank => div().into_any_element(),
        Section::Error(text) => {
            let title = div()
                .text_size(cx.theme().font_sizes.sm)
                .line_height(font::line_height(cx.theme().font_sizes.sm, window))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.destructive)
                .child("ERROR");
            let text = code(Lines::Error(text.clone()));
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(title)
                .child(framed(
                    name,
                    text,
                    room.corner,
                    lined(colors.destructive),
                    cx,
                ))
                .into_any_element()
        }
    }
}

fn sideways(name: Name, content: impl IntoElement) -> Sideways {
    let content = content.into_any_element();
    Sideways { name, content }
}

/// On a background of its own.
fn framed(
    name: Name,
    content: impl IntoElement,
    corner: Pixels,
    line: Option<Color>,
    cx: &App,
) -> AnyElement {
    div()
        .bg(cx.theme().colors.surface2)
        .rounded_b(corner)
        .when_some(line, |own, color| {
            own.border_1().border_color(color).rounded(radius::BASE)
        })
        .child(padded(name, content))
        .into_any_element()
}

fn padded(name: Name, content: impl IntoElement) -> Sideways {
    sideways(name, div().p(PADDING).child(content))
}

fn titled(title: &'static str, content: impl IntoElement, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex()
        .flex_col()
        .gap_3()
        .px_4()
        .py_4()
        .border_b_1()
        .border_color(theme.colors.border)
        .child(
            div()
                .text_size(theme.font_sizes.base)
                .line_height(font::line_height(theme.font_sizes.base, window))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.colors.foreground)
                .child(title),
        )
        .child(content)
}

fn field(label: &str, value: Letters, lettering: Lettering, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex()
        .items_start()
        .gap_4()
        .line_height(lettering.line_height)
        .child(
            div()
                .w(FIELD_LABEL)
                .flex_none()
                .text_size(theme.font_sizes.sm)
                .text_color(theme.colors.foreground_muted)
                .child(SharedString::from(label)),
        )
        .child(div().flex_1().min_w_0().child(value))
}

fn nothing(window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let mut text = div()
        .p(PADDING)
        .text_size(theme.font_sizes.base)
        .line_height(font::line_height(theme.font_sizes.base, window))
        .text_color(theme.colors.foreground_muted)
        .child("No additional details available");
    text.text_style().font_style = Some(FontStyle::Italic);
    text.into_any_element()
}

/// In place of what has not come yet.
fn waiting(cx: &App) -> AnyElement {
    let line = |width| {
        div()
            .h_3()
            .w(relative(width))
            .rounded(radius::FULL)
            .bg(cx.theme().colors.surface3)
    };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .children([1., 0.72, 0.48].map(line))
        .into_any_element()
}
