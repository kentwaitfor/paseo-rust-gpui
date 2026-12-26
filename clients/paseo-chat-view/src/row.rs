//! Where a row stands in the column of the chat.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Pixels, Window, div, px};
use paseo_chat::{Indent, Placed};
use paseo_ui::layout::Viewport;
use paseo_ui::theme::ActiveTheme;

/// Narrower chats have no room for an outline.
pub(crate) const OUTLINE_FROM: Pixels = px(918.);
/// What it takes from the left.
const OUTLINE: Pixels = px(44.);
/// Beside every row.
const BESIDE: Pixels = px(8.);
/// From the side to what belongs to an unfolded turn, with a line in between.
const INDENT: Pixels = px(21.);

/// Whether the window is as narrow as a phone.
pub(crate) fn is_compact(window: &Window) -> bool {
    let size = window.viewport_size();
    Viewport::new(size.width.into(), size.height.into()).is_compact()
}

/// Beside the column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sides {
    pub left: Pixels,
    pub right: Pixels,
}

impl Sides {
    /// In a wide window without an outline.
    pub const PLAIN: Self = Self::both(px(16.));

    const fn both(side: Pixels) -> Self {
        Self {
            left: side,
            right: side,
        }
    }

    /// In a chat of this width.
    pub(crate) fn of(chat: Pixels, has_outline: bool, is_compact: bool, widest: Pixels) -> Self {
        if is_compact {
            Self::both(px(8.))
        } else {
            Self::beside_outline(chat, has_outline, widest)
        }
    }

    /// In a wide window. A chat with an outline keeps room for it. If there is enough, the column is in the middle
    /// all the same. The column gets no wider than `widest`.
    #[must_use]
    pub fn beside_outline(chat: Pixels, has_outline: bool, widest: Pixels) -> Self {
        if !has_outline || chat < OUTLINE_FROM {
            return Self::PLAIN;
        }
        let least = Self::PLAIN.left;
        let left = least + OUTLINE;
        Self {
            left,
            right: (chat - left - widest).clamp(least, left),
        }
    }

    /// How wide the content of a row is in a list of this width.
    pub(crate) fn content_width(self, list: Pixels, widest: Pixels) -> Pixels {
        (list - self.left - self.right).min(widest) - BESIDE * 2.
    }
}

/// The width that is left for this row.
pub(crate) fn width_in(width: Pixels, indent: Indent) -> Pixels {
    match indent {
        Indent::None | Indent::Opened => width,
        Indent::Nested | Indent::LastNested => width - INDENT,
    }
}

/// Puts something into the middle of the list.
pub(crate) fn column(sides: Sides) -> Div {
    div()
        .w_full()
        .pl(sides.left)
        .pr(sides.right)
        .flex()
        .flex_col()
        .items_center()
}

fn wrapper(cx: &App) -> Div {
    div().w_full().max_w(cx.theme().content_width).px(BESIDE)
}

/// The line beside what belongs to the row above.
pub(crate) fn rail(cx: &App) -> Div {
    div()
        .ml(px(1.))
        .pl(INDENT - px(2.))
        .border_l_1()
        .border_color(cx.theme().colors.border)
}

pub(crate) fn place(
    content: AnyElement,
    placed: &Placed,
    footer: Option<AnyElement>,
    sides: Sides,
    cx: &App,
) -> AnyElement {
    let gap = px(placed.gap_below);
    let row = match placed.indent {
        Indent::None => wrapper(cx).mb(gap).child(content),
        Indent::Opened => wrapper(cx).child(content).child(rail(cx).pb(gap)),
        Indent::Nested => wrapper(cx).child(rail(cx).pb(gap).child(content)),
        Indent::LastNested => wrapper(cx).mb(gap).child(rail(cx).child(content)),
    };
    column(sides)
        .child(row)
        .children(footer.map(|footer| wrapper(cx).child(footer)))
        .into_any_element()
}

/// What is not a row of the chat but stands in the same column.
pub(crate) fn place_plain(content: AnyElement, sides: Sides, cx: &App) -> Div {
    column(sides).child(wrapper(cx).child(content))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_makes_room_for_the_outline() {
        let sides = |chat| {
            let Sides { left, right } = Sides::beside_outline(px(chat), true, px(820.));
            (left, right)
        };
        assert_eq!(sides(917.), (px(16.), px(16.)));
        assert_eq!(sides(918.), (px(60.), px(38.)));
        assert_eq!(sides(1140.), (px(60.), px(60.)));
        let without = Sides::beside_outline(px(1140.), false, px(820.));
        assert_eq!(without, Sides::both(px(16.)));
        let widths = [without, Sides::beside_outline(px(1140.), true, px(820.))];
        assert_eq!(
            widths.map(|own| own.content_width(px(1140.), px(820.))),
            [px(804.); 2]
        );
    }
}
