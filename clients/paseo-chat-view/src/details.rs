//! What a tool call shows when it is open.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, FontStyle, FontWeight, Pixels, SharedString, Window, div, px, relative,
};
use paseo_chat::{Section, Told};
use paseo_ui::color::Color;
use paseo_ui::font;
use paseo_ui::names::Name;
use paseo_ui::theme::{ActiveTheme, radius};

use crate::names;
use crate::scroll::{Capped, Sideways};

/// One line of code.
const LINE: Pixels = px(18.);
const PADDING: Pixels = px(12.);
/// Below a command or a change, and after its longest line.
const EXTRA_BELOW: Pixels = px(12.);
const EXTRA_AFTER: Pixels = px(16.);
const FIELD_LABEL: Pixels = px(120.);
/// As many spaces as a browser takes at most for a tab.
const TAB: usize = 8;

const ADDED: Color = Color::hex(0x2ea043).alpha(0.15);
const REMOVED: Color = Color::hex(0xf85149).alpha(0.1);

/// Where they are.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Room {
    /// They get no higher and scroll then.
    pub(crate) most: Pixels,
    /// Of the card whose lower end they fill.
    pub(crate) corner: Pixels,
}

impl Room {
    /// In the card of a call.
    pub(crate) const CARD: Self = Self {
        most: px(400.),
        corner: px(7.),
    };
    /// Among other things that the user reads before saying yes.
    pub(crate) const APPROVAL: Self = Self {
        most: px(200.),
        corner: px(0.),
    };
}

/// Draws them for the call with this name.
pub(crate) fn details(
    call: &Name,
    told: &Told,
    room: Room,
    window: &Window,
    cx: &App,
) -> AnyElement {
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
        let drawn = draw(section, names::code(call, at), corner, window, cx);
        div()
            .when_some(background(section, cx), |own, color| own.bg(color))
            .rounded_b(corner)
            .child(drawn)
    });
    let content = div()
        .flex()
        .flex_col()
        .gap(if is_close { px(8.) } else { px(16.) })
        .children(sections);
    Capped {
        name: names::details(call),
        most: room.most,
        latest: None,
        content: content.into_any_element(),
    }
    .into_any_element()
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

fn draw(section: &Section, name: Name, corner: Pixels, window: &Window, cx: &App) -> AnyElement {
    let colors = &cx.theme().colors;
    match section {
        Section::Command { command, output } => {
            let output = output
                .as_ref()
                .map(|output| code(&format!("\n{output}"), cx));
            let first = div()
                .flex()
                .child(code("$ ", cx).text_color(colors.foreground_muted))
                .child(code(command, cx));
            let content = div()
                .p(PADDING)
                .mr(EXTRA_AFTER)
                .child(first)
                .children(output);
            div()
                .pb(EXTRA_BELOW)
                .child(sideways(name, content))
                .into_any_element()
        }
        Section::Change(edit) => {
            let lines = changed(
                edit.unified_diff.as_deref(),
                [edit.old_string.as_deref(), edit.new_string.as_deref()],
            );
            let lines = lines.into_iter().map(|(change, line)| {
                let color = match change {
                    Change::None => colors.foreground_muted,
                    _ => colors.foreground,
                };
                let line = code(&line, cx).text_color(color).py_1();
                match change {
                    Change::None => line,
                    Change::Added => line.bg(ADDED),
                    Change::Removed => line.bg(REMOVED),
                }
            });
            let content = div().p(PADDING).mr(EXTRA_AFTER).children(lines);
            sideways(name, content).into_any_element()
        }
        Section::File {
            text,
            path,
            first_line,
        } => {
            let first = first_line.filter(|_| !path.is_empty());
            let numbers = first.map(|first| {
                code(&numbers(first.0, text.split('\n').count()), cx)
                    .flex_none()
                    .text_color(colors.foreground_muted)
                    .opacity(0.6)
            });
            let content = div().flex().children(numbers).child(code(text, cx));
            padded(name, content).into_any_element()
        }
        Section::Code(text) => padded(name, code(text, cx)).into_any_element(),
        Section::Lines(text) => code(text, cx).into_any_element(),
        Section::Text(text) => div()
            .p(PADDING)
            .text_size(cx.theme().font_sizes.base)
            .line_height(px(22.))
            .text_color(colors.foreground)
            .child(SharedString::from(text))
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
            .child(framed(name, code(text, cx), corner, cx))
            .into_any_element(),
        Section::Prose { title, text } => {
            let size = cx.theme().font_sizes.content;
            let text = div()
                .text_size(size)
                .line_height((size * 1.5).round())
                .text_color(colors.foreground)
                .child(SharedString::from(text));
            titled(title, text, window, cx).into_any_element()
        }
        Section::Fields { title, fields } => {
            let fields = fields.iter().map(|(label, value)| field(label, value, cx));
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
            let text = code(text, cx).text_color(colors.destructive);
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(title)
                .child(framed(name, text, corner, cx))
                .into_any_element()
        }
    }
}

fn sideways(name: Name, content: impl IntoElement) -> Sideways {
    let content = content.into_any_element();
    Sideways { name, content }
}

/// On a background of its own.
fn framed(name: Name, content: impl IntoElement, corner: Pixels, cx: &App) -> AnyElement {
    div()
        .bg(cx.theme().colors.surface2)
        .rounded_b(corner)
        .child(padded(name, content))
        .into_any_element()
}

fn padded(name: Name, content: impl IntoElement) -> Sideways {
    sideways(name, div().p(PADDING).child(content))
}

fn code(text: &str, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .font_family(font::code(cx))
        .text_size(theme.font_sizes.code)
        .line_height(LINE)
        .whitespace_nowrap()
        .text_color(theme.colors.foreground)
        .child(SharedString::from(without_tabs(text)))
}

/// GPUI does not know where a tab ends.
fn without_tabs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut column = 0;
    for char in text.chars() {
        match char {
            '\t' => {
                let width = TAB - column % TAB;
                out.extend(std::iter::repeat_n(' ', width));
                column += width;
            }
            '\r' => {}
            '\n' => {
                out.push(char);
                column = 0;
            }
            _ => {
                out.push(char);
                column += 1;
            }
        }
    }
    out
}

/// The numbers of so many lines, one below the other.
fn numbers(first: f64, count: usize) -> String {
    let number = |at: usize| first + at as f64;
    let digits = number(count - 1).to_string().len().max(2);
    let lines = (0..count).map(|at| format!("{:>digits$} ", number(at)));
    lines.collect::<Vec<_>>().join("\n")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    None,
    Added,
    Removed,
}

/// Its lines, until the reader of changes is there.
fn changed(diff: Option<&str>, [old, new]: [Option<&str>; 2]) -> Vec<(Change, String)> {
    let all = |change, text: Option<&str>| {
        let lines = text.filter(|text| !text.is_empty()).into_iter();
        lines
            .flat_map(str::lines)
            .map(move |line| (change, line.to_owned()))
            .collect::<Vec<_>>()
    };
    let Some(diff) = diff.filter(|diff| !diff.is_empty()) else {
        return [all(Change::Removed, old), all(Change::Added, new)].concat();
    };
    let lines = diff.lines().filter(|line| {
        let heads = ["--- ", "+++ ", "diff ", "index "];
        !heads.iter().any(|head| line.starts_with(head))
    });
    lines
        .map(|line| match line.as_bytes().first() {
            Some(b'+') => (Change::Added, line[1..].to_owned()),
            Some(b'-') => (Change::Removed, line[1..].to_owned()),
            Some(b' ') => (Change::None, line[1..].to_owned()),
            _ => (Change::None, line.to_owned()),
        })
        .collect()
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

fn field(label: &str, value: &str, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    div()
        .flex()
        .items_start()
        .gap_4()
        .line_height((size * 1.5).round())
        .child(
            div()
                .w(FIELD_LABEL)
                .flex_none()
                .text_size(theme.font_sizes.sm)
                .text_color(theme.colors.foreground_muted)
                .child(SharedString::from(label)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(size)
                .text_color(theme.colors.foreground)
                .child(SharedString::from(value)),
        )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_goes_to_the_next_stop() {
        assert_eq!(without_tabs("a\tb\r\n\tc"), "a       b\n        c");
    }

    #[test]
    fn numbers_stand_below_each_other() {
        assert_eq!(numbers(9., 2), " 9 \n10 ");
        assert_eq!(numbers(1., 1), " 1 ");
    }

    #[test]
    fn a_change_is_what_went_and_what_came() {
        let lines = changed(None, [Some("a\nb"), Some("c")]);
        let kinds: Vec<_> = lines.iter().map(|(change, _)| *change).collect();
        assert_eq!(kinds, [Change::Removed, Change::Removed, Change::Added]);
        let lines = changed(Some("--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y\n z"), [None, None]);
        let texts: Vec<_> = lines.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(texts, ["@@ -1 +1 @@", "x", "y", "z"]);
    }
}
