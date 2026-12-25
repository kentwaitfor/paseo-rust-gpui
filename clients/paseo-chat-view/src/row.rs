//! Where a row stands in the column of the chat.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Pixels, Window, div, px};
use paseo_chat::{Indent, Placed};
use paseo_ui::layout::Viewport;
use paseo_ui::theme::ActiveTheme;

/// The widest that a chat gets.
const WIDEST: Pixels = px(820.);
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
pub(crate) fn gutter(is_compact: bool) -> Pixels {
    if is_compact { px(8.) } else { px(16.) }
}

/// How wide the content of a row is in a list of this width.
pub(crate) fn content_width(list: Pixels, is_compact: bool) -> Pixels {
    (list - gutter(is_compact) * 2.).min(WIDEST) - BESIDE * 2.
}

/// The width that is left for this row.
pub(crate) fn width_in(width: Pixels, indent: Indent) -> Pixels {
    match indent {
        Indent::None | Indent::Opened => width,
        Indent::Nested | Indent::LastNested => width - INDENT,
    }
}

/// Puts something into the middle of the list.
pub(crate) fn column(is_compact: bool) -> Div {
    div()
        .w_full()
        .px(gutter(is_compact))
        .flex()
        .flex_col()
        .items_center()
}

fn wrapper() -> Div {
    div().w_full().max_w(WIDEST).px(BESIDE)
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
    is_compact: bool,
    cx: &App,
) -> AnyElement {
    let gap = px(placed.gap_below);
    let row = match placed.indent {
        Indent::None => wrapper().mb(gap).child(content),
        Indent::Opened => wrapper().child(content).child(rail(cx).pb(gap)),
        Indent::Nested => wrapper().child(rail(cx).pb(gap).child(content)),
        Indent::LastNested => wrapper().mb(gap).child(rail(cx).child(content)),
    };
    column(is_compact)
        .child(row)
        .children(footer.map(|footer| wrapper().child(footer)))
        .into_any_element()
}

/// What is not a row of the chat but stands in the same column.
pub(crate) fn place_plain(content: AnyElement, is_compact: bool) -> Div {
    column(is_compact).child(wrapper().child(content))
}
