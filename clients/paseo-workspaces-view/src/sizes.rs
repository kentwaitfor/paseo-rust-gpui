//! The sizes of the list. The space around what can be seen is the same for every kind of item, so
//! each kind has its own space around its box.

use gpui::{Pixels, Window, px};
use paseo_ui::layout::Sizing;
use paseo_ui::pointer;
use paseo_ui::theme::icon;

use crate::adding::is_compact;

/// Between the items.
pub(crate) const GAP: Pixels = px(2.);
/// Of a title of a row, and of what is beside it.
pub(crate) const TITLE_LINE: Pixels = px(20.);
/// Of all smaller text.
pub(crate) const LINE: Pixels = px(16.);
pub(crate) const PADDING: Pixels = px(8.);
/// At the end of an item.
pub(crate) const END: Pixels = px(12.);
/// Below every group.
pub(crate) const GROUP_END: Pixels = px(14.);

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
}

impl Sizes {
    pub(crate) fn new(window: &Window, cx: &gpui::App) -> Self {
        Self {
            sizing: pointer::sizing(window, cx),
            is_compact: is_compact(window),
        }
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
        match item {
            Item::Row => self.pick(36., 44.),
            Item::Group => self.pick(30., 44.),
            Item::Link => self.pick(24., 36.),
        }
    }

    /// In the header of a section.
    pub(crate) fn above_title(self) -> Pixels {
        self.pick(8., 16.)
    }

    pub(crate) fn below_title(self) -> Pixels {
        self.pick(8., 4.)
    }

    /// The original draws no line between sections any more, but its place is still there.
    pub(crate) fn rule(self) -> Pixels {
        self.pick(1., 0.)
    }

    /// Below the header of a closed section that shows nothing.
    pub(crate) fn below_closed(self) -> Pixels {
        self.pick(0., 12.)
    }

    /// How far below its top what can be seen of an item starts.
    fn before_ink(self, item: Item) -> Pixels {
        let ink = if item == Item::Link {
            LINE
        } else {
            self.icon()
        };
        match item {
            Item::Row => PADDING + (TITLE_LINE - ink) / 2.,
            Item::Group | Item::Link => (self.height(item) - ink) / 2.,
        }
    }

    fn after_ink(self, item: Item) -> Pixels {
        match (item, self.sizing) {
            (Item::Row, Sizing::Touch) => PADDING,
            _ => self.before_ink(item),
        }
    }

    /// The space between the header of a section and its first item.
    pub(crate) fn before(self, first: Item) -> Pixels {
        self.pick(21., 16.) - self.below_title() - self.before_ink(first)
    }

    /// The space between the last item of a section and the next header.
    pub(crate) fn after(self, last: Item) -> Pixels {
        self.pick(29., 32.) - self.after_ink(last) - GAP - self.rule() - self.above_title()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Paseo's own code computes them.
    #[test]
    fn the_space_around_items_is_the_original_s() {
        for (sizing, before, after) in [
            (Sizing::Pointer, [3., 6., 9.], [8., 11., 14.]),
            (Sizing::Touch, [4., 0., 2.], [6., 2., 4.]),
        ] {
            let sizes = Sizes {
                sizing,
                is_compact: false,
            };
            let items = [Item::Row, Item::Group, Item::Link];
            assert_eq!(items.map(|item| sizes.before(item)), before.map(px));
            assert_eq!(items.map(|item| sizes.after(item)), after.map(px));
        }
    }
}
