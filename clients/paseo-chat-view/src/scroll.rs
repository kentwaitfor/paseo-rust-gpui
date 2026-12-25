//! Parts of a chat that scroll by themselves.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Pixels, Point, ScrollEvent, ScrollHandle, SharedString, Window, div, px,
};
use paseo_ui::names::{Name, Named};
use paseo_ui::scroller;

/// Something that gets no higher than `most` and scrolls then. The chat around it stays where it
/// is until this is at its end.
#[derive(IntoElement)]
pub(crate) struct Capped {
    pub(crate) name: Name,
    pub(crate) most: Pixels,
    /// It goes to its end each time that this is another one.
    pub(crate) latest: Option<SharedString>,
    pub(crate) content: AnyElement,
}

#[derive(Default)]
struct Place {
    handle: ScrollHandle,
    latest: Option<SharedString>,
}

/// Whether something that is at `after` now has moved, or could have.
fn has_moved(after: Point<Pixels>, by: Point<Pixels>, most: Point<Pixels>) -> bool {
    let moves = |after: Pixels, by: Pixels, most: Pixels| {
        let before = after - by;
        (by > px(0.) && before < px(0.)) || (by < px(0.) && before > -most)
    };
    if by.y.abs() >= by.x.abs() {
        moves(after.y, by.y, most.y)
    } else {
        moves(after.x, by.x, most.x)
    }
}

/// Keeps what is around from scrolling too.
pub(crate) fn keep(handle: &ScrollHandle, event: &ScrollEvent, window: &Window, cx: &mut App) {
    let by = event.delta.pixel_delta(window.line_height());
    if has_moved(handle.offset(), by, handle.max_offset()) {
        cx.stop_propagation();
    }
}

impl RenderOnce for Capped {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            name,
            most,
            latest,
            content,
        } = self;
        let key = SharedString::from(name.as_str().to_owned());
        let place = window.use_keyed_state(key, cx, |_, _| Place::default());
        let handle = place.read(cx).handle.clone();
        if latest.is_some() && place.read(cx).latest != latest {
            handle.scroll_to_bottom();
            place.update(cx, |place, _| place.latest = latest);
        }
        let own = handle.clone();
        div()
            .named(name)
            .w_full()
            .max_h(most)
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&handle)
            .on_scroll(move |event, window, cx| keep(&own, event, window, cx))
            .child(content)
    }
}

/// Something that keeps its width and scrolls sideways.
#[derive(IntoElement)]
pub(crate) struct Sideways {
    pub(crate) name: Name,
    pub(crate) content: AnyElement,
}

impl RenderOnce for Sideways {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { name, content } = self;
        let key = SharedString::from(name.as_str().to_owned());
        let handle = window.use_keyed_state(key, cx, |_, _| ScrollHandle::new());
        let handle = handle.read(cx).clone();
        let own = handle.clone();
        let content = div()
            .named(name)
            .w_full()
            .flex()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&handle)
            .on_scroll(move |event, window, cx| {
                let by = event.delta.pixel_delta(window.line_height());
                if by.x.abs() > by.y.abs() {
                    keep(&own, event, window, cx);
                }
            })
            .child(div().flex_none().min_w_full().child(content));
        scroller::sideways(content)
    }
}

#[cfg(test)]
mod tests {
    use gpui::point;

    use super::*;

    #[test]
    fn it_lets_go_at_its_ends() {
        let most = point(px(0.), px(100.));
        let moved =
            |after: f32, by: f32| has_moved(point(px(0.), px(after)), point(px(0.), px(by)), most);
        assert!(moved(-30., -30.));
        assert!(!moved(30., 30.), "it was at its start");
        assert!(!moved(-130., -30.), "it was at its end");
        assert!(moved(20., 50.), "it got to its start");
    }

    #[test]
    fn what_fits_does_not_hold_anything() {
        let by = point(px(0.), px(-30.));
        assert!(!has_moved(by, by, point(px(0.), px(0.))));
    }
}
