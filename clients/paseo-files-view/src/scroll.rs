//! A long list whose rows have known heights. Only those that can be seen are made.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Pixels, ScrollHandle, Window, div, point, px};
use paseo_ui::names::{Name, Named};
use paseo_ui::scrollbar::Over;

/// Above the first row.
const START: Pixels = px(8.);
/// So many rows more are made, above and below.
const BEYOND: usize = 4;

/// All rows are equally high, except for one at most.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heights {
    pub count: usize,
    pub row: Pixels,
    /// Which one is higher, and by how much.
    pub higher: Option<(usize, Pixels)>,
    /// Below the last row.
    pub end: Pixels,
}

impl Heights {
    fn top(&self, at: usize) -> Pixels {
        let more = self.higher.filter(|(higher, _)| *higher < at);
        START + self.row * at + more.map_or(px(0.), |(_, more)| more)
    }

    fn whole(&self) -> Pixels {
        self.top(self.count) + self.end
    }

    fn seen(&self, scrolled: Pixels, view: Pixels) -> Range<usize> {
        let at = |place: Pixels| ((place - START) / self.row).max(0.) as usize;
        let end = (at(scrolled + view) + 1 + BEYOND).min(self.count);
        at(scrolled).saturating_sub(BEYOND).min(end)..end
    }

    /// How far to scroll so that a row can be seen, if it can't be seen now.
    pub fn near(&self, at: usize, now: Pixels, view: Pixels) -> Pixels {
        now.max(self.top(at + 1) - view).min(self.top(at))
    }

    /// How far to scroll so that a row is in the middle.
    pub fn centered(&self, at: usize, view: Pixels) -> Pixels {
        let middle = self.top(at) - (view - self.row) / 2.;
        middle.min(self.whole() - view).max(px(0.))
    }
}

pub fn scroll_to(handle: &ScrollHandle, to: Pixels) {
    handle.set_offset(point(px(0.), -to));
}

/// `row` makes one of the rows. The bar at the side is for a mouse.
pub fn rows<V: 'static>(
    name: Name,
    handle: &ScrollHandle,
    heights: Heights,
    has_bar: bool,
    (window, cx): (&mut Window, &mut Context<V>),
    mut row: impl FnMut(usize, &mut Window, &mut Context<V>) -> Option<AnyElement>,
) -> AnyElement {
    let view = match handle.bounds().size.height {
        // It was never drawn.
        height if height <= px(0.) => window.viewport_size().height,
        height => height,
    };
    let most = (heights.whole() - view).max(px(0.));
    let scrolled = (-handle.offset().y).clamp(px(0.), most);
    let seen = heights.seen(scrolled, view);
    let (first, last) = (seen.start, seen.end);
    let made: Vec<_> = seen.filter_map(|at| row(at, window, cx)).collect();
    let bar = has_bar.then(|| {
        Over::new(
            Name::of(name.as_str(), "bar").as_str().to_owned(),
            handle.clone(),
        )
    });
    let list = div()
        .named(name)
        .size_full()
        .overflow_y_scroll()
        .track_scroll(handle)
        .child(div().h(heights.top(first)))
        .children(made)
        .child(div().h(heights.whole() - heights.top(last)));
    div()
        .relative()
        .size_full()
        .child(list)
        .children(bar)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_seen_is_made() {
        let heights = Heights {
            count: 100,
            row: px(10.),
            higher: Some((50, px(2.))),
            end: px(16.),
        };
        assert_eq!(heights.whole(), px(1026.));
        assert_eq!(heights.seen(px(0.), px(98.)), 0..14);
        assert_eq!(heights.seen(px(508.), px(100.)), 46..65);
        assert_eq!(heights.seen(px(926.), px(100.)), 87..100);
        assert_eq!(heights.centered(0, px(100.)), px(0.));
        assert_eq!(heights.centered(20, px(100.)), px(163.));
        assert_eq!(heights.centered(99, px(100.)), px(926.));
    }
}
