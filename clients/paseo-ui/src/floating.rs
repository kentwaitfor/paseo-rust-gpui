//! What floats beside something else, over everything, and stays in the window.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, Point, Size, Style, Window, point, px, relative,
};

/// The least distance to the edges of the window.
const MARGIN: Pixels = px(8.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    /// The side where it goes: the other one if it does not fit here and there is more room there.
    fn with_room(
        self,
        anchor: Bounds<Pixels>,
        content: Size<Pixels>,
        window: Size<Pixels>,
    ) -> Self {
        let above = anchor.top();
        let below = window.height - anchor.bottom();
        let before = anchor.left();
        let after = window.width - anchor.right();
        match self {
            Self::Bottom if below < content.height && above > below => Self::Top,
            Self::Top if above < content.height && below > above => Self::Bottom,
            Self::Left if before < content.width && after > before => Self::Right,
            Self::Right if after < content.width && before > after => Self::Left,
            side => side,
        }
    }
}

/// Where something above or below another is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    Start,
    Center,
}

/// Where the content goes: beside the anchor, at a distance.
fn place(
    anchor: Bounds<Pixels>,
    content: Size<Pixels>,
    window: Size<Pixels>,
    (side, align): (Side, Align),
    distance: Pixels,
) -> Point<Pixels> {
    let middle = anchor.center() - point(content.width / 2., content.height / 2.);
    let x = match align {
        Align::Start => anchor.left(),
        Align::Center => middle.x,
    };
    let wanted = match side.with_room(anchor, content, window) {
        Side::Bottom => point(x, anchor.bottom() + distance),
        Side::Top => point(x, anchor.top() - content.height - distance),
        Side::Left => point(anchor.left() - content.width - distance, middle.y),
        Side::Right => point(anchor.right() + distance, middle.y),
    };
    let last = point(window.width, window.height) - point(content.width, content.height);
    point(
        wanted.x.min(last.x - MARGIN).max(MARGIN),
        wanted.y.min(last.y - MARGIN).max(MARGIN),
    )
}

/// Puts `content` beside the element that this is a child of.
pub(crate) fn beside(side: Side, distance: Pixels, content: impl IntoElement) -> Beside {
    Beside {
        side,
        align: Align::Center,
        distance,
        content: Some(content.into_any_element()),
    }
}

pub(crate) struct Beside {
    side: Side,
    align: Align,
    distance: Pixels,
    content: Option<AnyElement>,
}

impl Beside {
    /// Where the other one starts, and not centered.
    pub(crate) fn at_start(self) -> Self {
        Self {
            align: Align::Start,
            ..self
        }
    }
}

impl Element for Beside {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        // As large as its parent, whose place it needs to know.
        let mut style = Style {
            position: gpui::Position::Absolute,
            ..Style::default()
        };
        style.inset.top = px(0.).into();
        style.inset.left = px(0.).into();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(mut content) = self.content.take() else {
            return;
        };
        let any = AvailableSpace::MaxContent;
        let size = content.layout_as_root(gpui::size(any, any), window, cx);
        let place = place(
            bounds,
            size,
            window.viewport_size(),
            (self.side, self.align),
            self.distance,
        );
        window.defer_draw(content, place, 1, None);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    const WINDOW: Size<Pixels> = size(px(1200.), px(800.));

    fn placed(anchor: [f32; 4], content: [f32; 2], side: Side) -> [f32; 2] {
        let [x, y, width, height] = anchor.map(px);
        let anchor = Bounds::new(point(x, y), size(width, height));
        let content = size(px(content[0]), px(content[1]));
        let place = place(anchor, content, WINDOW, (side, Align::Center), px(8.));
        [place.x.into(), place.y.into()]
    }

    /// Measured in the original.
    #[test]
    fn it_is_centered_but_not_too_close_to_an_edge() {
        let below = |anchor, content| placed(anchor, content, Side::Bottom);
        assert_eq!(below([284., 4.5, 26., 26.], [156., 29.]), [219., 38.5]);
        assert_eq!(below([11., 4.5, 26., 26.], [148., 29.]), [8., 38.5]);
        let above = |anchor, content| placed(anchor, content, Side::Top);
        assert_eq!(above([8., 766., 28., 28.], [129., 29.]), [8., 729.]);
        let after = |anchor, content| placed(anchor, content, Side::Right);
        assert_eq!(after([4., 4.5, 26., 26.], [148., 29.]), [38., 8.]);
    }

    #[test]
    fn it_changes_sides_only_when_the_other_one_has_more_room() {
        let bottom = [600., 770., 26., 26.];
        assert_eq!(placed(bottom, [100., 29.], Side::Bottom)[1], 733.);
        let top = [600., 4., 26., 26.];
        assert_eq!(placed(top, [100., 29.], Side::Top)[1], 38.);
        let right = [1160., 400., 26., 26.];
        assert_eq!(placed(right, [100., 29.], Side::Right)[0], 1052.);
        let left = [4., 400., 26., 26.];
        assert_eq!(placed(left, [100., 29.], Side::Left)[0], 38.);
    }
}
