//! A bit of text and of code, as they look with what is chosen.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    App, Div, FontWeight, HighlightStyle, Hsla, Pixels, Role, SharedString, Stateful, StyledText,
    div, px,
};
use paseo_highlight::{Appearance, Styles, Theme as Syntax, highlight};
use paseo_ui::color::Color;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, Scheme, Theme, radius};

use crate::names;
use paseo_ui::card::card;

const BEFORE: &str = r#"// Format a price for display
export function formatPrice(cents: number) {
  const amount = cents / 100;
  return "$" + amount;
}"#;

const AFTER: &str = r#"// Format a price for display
export function formatPrice(cents: number): string {
  const amount = cents / 100;
  return `$${amount.toFixed(2)}`;
}"#;

/// Of the changes, in every theme.
const ADDED: Color = Color::hex(0x2ea043);
const REMOVED: Color = Color::hex(0xf85149);

/// How the preview looks. A person may still be typing it.
pub(crate) struct Look {
    pub content_size: Pixels,
    pub code_size: Pixels,
    pub code_font: SharedString,
    pub syntax: Syntax,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    None,
    Added,
    Removed,
}

type Pieces = Vec<(Range<usize>, Option<Styles>)>;

struct Line {
    change: Change,
    text: &'static str,
    pieces: Pieces,
}

/// The lines of the two, with a changed one first as it was and then as it is.
fn lines() -> Vec<Line> {
    let read = |code: &'static str| code.lines().zip(highlight(code, "ts"));
    let line = |change, (text, tokens): (&'static str, Vec<paseo_highlight::Token<'_>>)| {
        let mut at = 0;
        let pieces = tokens.into_iter().map(|token| {
            let start = at;
            at += token.text.len();
            (start..at, token.styles)
        });
        Line {
            change,
            text,
            pieces: pieces.collect(),
        }
    };
    let pairs = read(BEFORE).zip(read(AFTER));
    let lines = pairs.flat_map(|(before, after)| {
        if before.0 == after.0 {
            return vec![line(Change::None, before)];
        }
        vec![line(Change::Removed, before), line(Change::Added, after)]
    });
    lines.collect()
}

pub(crate) fn preview(look: &Look, cx: &App) -> Div {
    let theme = cx.theme();
    let sample = "Readable content and code preview";
    let size = look.content_size;
    let content = div()
        .named(names::SAMPLE)
        .px_3()
        .mb_2()
        .text_size(size)
        .line_height((size * 1.4).round())
        .child(sample);
    let code = lines().into_iter().enumerate();
    let code = code.map(|(at, line)| draw(names::preview(at), &line, look, theme));
    let inside = div()
        .named(Name::new("settings-preview"))
        .role(Role::Image)
        .aria_label("Live preview of content typography, syntax theme, and code font")
        .py_2()
        .rounded(radius::LG)
        .overflow_hidden()
        .text_color(theme.colors.foreground)
        .child(content)
        .children(code);
    card(theme).child(inside)
}

fn draw(name: Name, line: &Line, look: &Look, theme: &Theme) -> Stateful<Div> {
    let signals = &theme.colors.signals;
    let (mark, color, ground) = match line.change {
        Change::None => ("  ", theme.colors.foreground_muted, None),
        Change::Added => ("+ ", signals.diff_addition, Some(ADDED.alpha(0.15))),
        Change::Removed => ("- ", signals.diff_deletion, Some(REMOVED.alpha(0.1))),
    };
    let colors = look.syntax.colors(match theme.scheme {
        Scheme::Light => Appearance::Light,
        Scheme::Dark => Appearance::Dark,
    });
    let colored = |color: Color| HighlightStyle {
        color: Some(Hsla::from(color)),
        font_weight: Some(FontWeight::NORMAL),
        ..HighlightStyle::default()
    };
    let start = std::iter::once((0..mark.len(), colored(color)));
    let pieces = line.pieces.iter().filter_map(|(range, styles)| {
        let style = styles.as_ref().and_then(Styles::single)?;
        let range = mark.len() + range.start..mark.len() + range.end;
        Some((range, colored(Color::hex(colors.of(style).0))))
    });
    let text = StyledText::new(format!("{mark}{}", line.text));
    let text = text.with_highlights(start.chain(pieces).collect::<Vec<_>>());
    div()
        .named(name)
        .px_3()
        .when_some(ground, |row, ground| row.bg(ground))
        .font_family(look.code_font.clone())
        .text_size(look.code_size)
        .line_height((look.code_size * 1.5).round().max(px(1.)))
        .whitespace_nowrap()
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_line_comes_as_it_was_and_as_it_is() {
        let changes: Vec<_> = lines().iter().map(|line| line.change).collect();
        let (same, added, removed) = (Change::None, Change::Added, Change::Removed);
        assert_eq!(changes, [same, removed, added, same, removed, added, same]);
    }
}
