//! The bar that shows where in the chat one is.

use gpui::prelude::*;
use gpui::{Div, Pixels, Stateful, div, px};
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, radius};

use crate::names;

const SHORTEST: Pixels = px(36.);
const WIDTH: Pixels = px(8.);
const THUMB: Pixels = px(4.);
/// How wide it is for the mouse.
const GRAB: Pixels = px(12.);

/// All lengths of a list that is longer than its view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bar {
    pub(crate) thumb: Pixels,
    pub(crate) top: Pixels,
    /// How far the list and the thumb can go.
    most: Pixels,
    room: Pixels,
}

impl Bar {
    /// `None` if there is nothing to scroll. `most` is how far the list can go.
    pub(crate) fn new(view: Pixels, most: Pixels, offset: Pixels) -> Option<Self> {
        if view <= px(0.) || most <= px(0.) {
            return None;
        }
        let thumb = (view * (view / (view + most))).max(SHORTEST).min(view);
        let room = view - thumb;
        let top = room * (offset.clamp(px(0.), most) / most);
        Some(Self {
            thumb,
            top,
            most,
            room,
        })
    }

    /// Where the list is after the thumb was dragged so far.
    pub(crate) fn offset_after(self, start: Pixels, dragged: Pixels) -> Pixels {
        let moved = if self.room > px(0.) {
            dragged * (self.most / self.room)
        } else {
            px(0.)
        };
        (start + moved).clamp(px(0.), self.most)
    }

    /// The thumb, to be put into [`track`].
    pub(crate) fn draw(self, is_held: bool, theme: &Theme) -> Stateful<Div> {
        let name = names::SCROLLBAR_GRAB;
        let resting = gpui::Hsla::from(theme.colors.foreground_extra_muted).opacity(0.4);
        let active = theme.colors.foreground_muted;
        let thumb = div()
            .w(THUMB)
            .h_full()
            .rounded(radius::FULL)
            .bg(resting)
            .when(is_held, |thumb| thumb.bg(active))
            .group_hover(name.as_str().to_owned(), move |style| style.bg(active));
        div()
            .absolute()
            .top(self.top)
            .right((WIDTH - GRAB) / 2.)
            .w(GRAB)
            .h(self.thumb)
            .flex()
            .justify_center()
            .group(name.as_str().to_owned())
            .map(|grab| {
                if is_held {
                    grab.cursor_grabbing()
                } else {
                    grab.cursor_grab()
                }
            })
            .child(thumb)
            .named(name)
    }
}

pub(crate) fn track() -> Stateful<Div> {
    div()
        .absolute()
        .top_0()
        .right_0()
        .bottom_0()
        .w(WIDTH)
        .named(names::SCROLLBAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_shows_how_much_there_is() {
        assert_eq!(Bar::new(px(100.), px(0.), px(0.)), None);
        let bar = Bar::new(px(100.), px(100.), px(50.)).unwrap();
        assert_eq!((bar.thumb, bar.top), (px(50.), px(25.)));
        assert_eq!(bar.offset_after(px(50.), px(25.)), px(100.));
        assert_eq!(bar.offset_after(px(50.), px(-10.)), px(30.));

        let long = Bar::new(px(100.), px(9900.), px(9900.)).unwrap();
        assert_eq!((long.thumb, long.top), (px(36.), px(64.)));
    }
}
