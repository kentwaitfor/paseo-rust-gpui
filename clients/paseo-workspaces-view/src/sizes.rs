//! The sizes of the list. The space around what can be seen is the same for every kind of item, so
//! each kind has its own space around its box.

use gpui::{App, Pixels, Window, px};
use paseo_ui::device::PhoneApp;
use paseo_ui::layout::Sizing;
use paseo_ui::pointer;
use paseo_ui::theme::{ActiveTheme, icon};

use crate::adding::is_compact;

/// Of a title, where nothing makes it higher.
pub(crate) const TITLE_LINE: Pixels = px(20.);
/// Of all smaller text, in the same places.
pub(crate) const LINE: Pixels = px(16.);
/// Beside what is in an item.
pub(crate) const PADDING: Pixels = px(8.);
/// At the end of an item.
pub(crate) const END: Pixels = px(12.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Item {
    Row,
    Group,
    Link,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Sizes {
    pub(crate) sizing: Sizing,
    /// On a phone, or in a window as narrow as one. There is less room for everything, and the
    /// sidebar covers the rest.
    pub(crate) is_compact: bool,
    /// How much larger the text is than at first. Everything that text has to fit into grows with
    /// it. With smaller text nothing gets smaller.
    pub(crate) scale: f32,
}

impl Sizes {
    pub(crate) fn new(window: &Window, cx: &App) -> Self {
        Self {
            sizing: pointer::sizing(window, cx),
            is_compact: is_compact(window),
            scale: scale(cx),
        }
    }

    fn scaled(self, size: Pixels) -> Pixels {
        (size * self.scale).round()
    }

    pub(crate) fn is_scaled(self) -> bool {
        self.scale > 1.
    }

    /// Between the items.
    pub(crate) fn gap(self) -> Pixels {
        self.scaled(px(2.))
    }

    /// Of a title of a row, and of what is beside it.
    pub(crate) fn title_line(self) -> Pixels {
        self.scaled(TITLE_LINE)
    }

    /// Of all smaller text.
    pub(crate) fn line(self) -> Pixels {
        self.scaled(LINE)
    }

    /// Above and below what is in a row.
    pub(crate) fn padding(self) -> Pixels {
        self.scaled(PADDING)
    }

    /// Below every group.
    pub(crate) fn group_end(self) -> Pixels {
        self.scaled(px(14.))
    }

    /// The text of the header of a group.
    pub(crate) fn group_text(self) -> Pixels {
        self.scaled(px(13.))
    }

    fn pick(self, pointer: f32, touch: f32) -> Pixels {
        match self.sizing {
            Sizing::Pointer => px(pointer),
            Sizing::Touch => px(touch),
        }
    }

    /// How high a tab is.
    pub(crate) fn chip(self) -> Pixels {
        self.pick(28., 32.)
    }

    pub(crate) fn is_touch(self) -> bool {
        self.sizing == Sizing::Touch
    }

    /// There is nothing that could rest over an item to see what it hides.
    pub(crate) fn shows_all(self) -> bool {
        self.is_touch()
    }

    pub(crate) fn tiny_icon(self) -> Pixels {
        self.pick(icon::XS.into(), 14.)
    }

    pub(crate) fn small_icon(self) -> Pixels {
        self.pick(icon::SM.into(), 18.)
    }

    /// Of the icons that lead items, and the place for the smaller ones.
    pub(crate) fn icon(self) -> Pixels {
        self.pick(icon::MD.into(), icon::TOUCH_MD.into())
    }

    /// At least, of an item.
    pub(crate) fn height(self, item: Item) -> Pixels {
        self.scaled(match item {
            Item::Row => self.pick(36., 44.),
            Item::Group => self.pick(30., 44.),
            Item::Link => self.pick(24., 36.),
        })
    }

    /// Of the header of a section.
    pub(crate) fn section(self) -> Pixels {
        self.scaled(self.pick(8., 16.) + LINE + self.pick(8., 4.))
    }

    pub(crate) fn above_title(self) -> Pixels {
        self.scaled(self.pick(8., 16.))
    }

    pub(crate) fn below_title(self) -> Pixels {
        self.scaled(self.pick(8., 4.))
    }

    /// The original draws no line between sections any more, but its place is still there.
    pub(crate) fn rule(self) -> Pixels {
        self.pick(1., 0.)
    }

    /// Below the header of a closed section that shows nothing.
    pub(crate) fn below_closed(self) -> Pixels {
        self.scaled(self.pick(0., 12.))
    }

    /// How far below its top what can be seen of an item starts.
    fn before_ink(self, item: Item) -> Pixels {
        let ink = if item == Item::Link {
            self.line()
        } else {
            self.icon()
        };
        match item {
            Item::Row => self.padding() + (self.title_line() - ink) / 2.,
            Item::Group | Item::Link => (self.height(item) - ink) / 2.,
        }
    }

    fn after_ink(self, item: Item) -> Pixels {
        match (item, self.sizing) {
            (Item::Row, Sizing::Touch) => self.padding(),
            _ => self.before_ink(item),
        }
    }

    /// The space between the header of a section and its first item.
    pub(crate) fn before(self, first: Item) -> Pixels {
        self.scaled(self.pick(21., 16.)) - self.below_title() - self.before_ink(first)
    }

    /// The space between the last item of a section and the next header.
    pub(crate) fn after(self, last: Item) -> Pixels {
        self.scaled(self.pick(29., 32.))
            - self.after_ink(last)
            - self.gap()
            - self.rule()
            - self.above_title()
    }
}

fn scale(cx: &App) -> f32 {
    let at_first = if PhoneApp::is_here(cx) { 15. } else { 14. };
    (cx.theme().font_sizes.base / px(at_first)).max(1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Paseo's own code computes them.
    #[test]
    fn the_space_around_items_is_the_original_s() {
        for (sizing, scale, before, after) in [
            (Sizing::Pointer, 1., [3., 6., 9.], [8., 11., 14.]),
            (Sizing::Touch, 1., [4., 0., 2.], [6., 2., 4.]),
            (Sizing::Pointer, 1.5, [1., 5.5, 14.], [9., 13.5, 22.]),
        ] {
            let sizes = Sizes {
                sizing,
                is_compact: false,
                scale,
            };
            let items = [Item::Row, Item::Group, Item::Link];
            assert_eq!(items.map(|item| sizes.before(item)), before.map(px));
            assert_eq!(items.map(|item| sizes.after(item)), after.map(px));
        }
    }
}
