//! What floats beside something else, over everything, and stays in the window.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, Point, Size, Style, Window, point, px, relative, size,
};

use crate::system_view::cover;
use crate::theme::radius;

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

/// Which edge of the content is in one line with which of the anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

/// Where the content goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spot {
    pub(crate) side: Side,
    pub(crate) align: Align,
    /// From the anchor.
    pub(crate) distance: Pixels,
    /// The least distance to the edges of the window.
    pub(crate) margin: Pixels,
    /// It goes to the other side when only that one has room.
    pub(crate) turns: bool,
    /// What is not counted at each edge of the content, as Paseo does with the line around a menu.
    pub(crate) uncounted: Pixels,
}

impl Spot {
    /// As a tooltip.
    pub(crate) const fn centered(side: Side, distance: Pixels) -> Self {
        Self {
            side,
            align: Align::Center,
            distance,
            margin: px(8.),
            turns: true,
            uncounted: px(0.),
        }
    }

    /// How high the content can be on its side.
    pub(crate) fn room(self, anchor: Bounds<Pixels>, window: Size<Pixels>) -> Pixels {
        let taken = match self.side {
            Side::Top => window.height - anchor.top() + self.distance,
            Side::Bottom => anchor.bottom() + self.distance,
            Side::Left | Side::Right => self.margin,
        };
        window.height - taken - self.margin
    }

    fn place(
        self,
        anchor: Bounds<Pixels>,
        content: Size<Pixels>,
        window: Size<Pixels>,
    ) -> Point<Pixels> {
        let whole = content;
        let content = whole.map(|length| length - self.uncounted * 2.);
        let middle = anchor.center() - point(content.width / 2., content.height / 2.);
        let x = match self.align {
            Align::Start => anchor.left(),
            Align::Center => middle.x,
            Align::End => anchor.right() - content.width,
        };
        let y = match self.align {
            Align::Start => anchor.top(),
            Align::Center => middle.y,
            Align::End => anchor.bottom() - content.height,
        };
        let side = if self.turns {
            self.side.with_room(anchor, content, window)
        } else {
            self.side
        };
        let wanted = match side {
            Side::Bottom => point(x, anchor.bottom() + self.distance),
            Side::Top => point(x, anchor.top() - content.height - self.distance),
            Side::Left => point(anchor.left() - content.width - self.distance, y),
            Side::Right => point(anchor.right() + self.distance, y),
        };
        let last = point(window.width, window.height) - point(content.width, content.height);
        let mut place = point(
            wanted.x.min(last.x - self.margin).max(self.margin),
            wanted.y.min(last.y - self.margin).max(self.margin),
        );
        if side == Side::Top {
            // Its lower edge is what stays.
            place.y += content.height - whole.height;
        }
        place
    }
}

/// Puts `content` beside the element that this is a child of.
pub(crate) fn beside(side: Side, distance: Pixels, content: impl IntoElement) -> Beside {
    beside_at(Spot::centered(side, distance), content)
}

pub(crate) fn beside_at(spot: Spot, content: impl IntoElement) -> Beside {
    let content = content.into_any_element();
    Beside {
        spot,
        anchor: None,
        first: None,
        behind: None,
        content: Some(Box::new(|_, _, _| content)),
    }
}

/// As [`beside_at`], with what `make` makes.
pub(crate) fn beside_made(
    spot: Spot,
    make: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> AnyElement + 'static,
) -> Beside {
    Beside {
        spot,
        anchor: None,
        first: None,
        behind: None,
        content: Some(Box::new(make)),
    }
}

/// Makes the content once it is known where the anchor is.
type Make = Box<dyn FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> AnyElement>;

/// Covers the window with `behind`, and puts what `make` makes over it, beside the element that this
/// is a child of.
pub(crate) fn over(
    spot: Spot,
    behind: impl IntoElement,
    make: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> AnyElement + 'static,
) -> Beside {
    Beside {
        spot,
        anchor: None,
        first: None,
        behind: Some(behind.into_any_element()),
        content: Some(Box::new(make)),
    }
}

/// Puts what `make` makes above the element that this is a child of, from its left edge on. `make`
/// gets how wide that element is, and how much room there is above it.
pub fn above(
    distance: Pixels,
    make: impl FnOnce(Size<Pixels>, &mut Window, &mut App) -> AnyElement + 'static,
) -> impl IntoElement {
    let spot = Spot {
        side: Side::Top,
        align: Align::Start,
        distance,
        margin: distance,
        turns: false,
        uncounted: px(0.),
    };
    beside_made(spot, move |anchor, window, cx| {
        let room = spot.room(anchor, window.viewport_size()) - window.insets().safe_area.top;
        make(size(anchor.size.width, room.max(px(0.))), window, cx)
    })
}

/// Where an anchor was when something opened beside it, in a window of this size.
pub(crate) type First = Rc<Cell<Option<(Size<Pixels>, Bounds<Pixels>)>>>;

pub(crate) struct Beside {
    spot: Spot,
    /// None for the element that this is a child of.
    anchor: Option<Bounds<Pixels>>,
    first: Option<First>,
    behind: Option<AnyElement>,
    content: Option<Make>,
}

impl Beside {
    /// Beside a point in the window.
    pub(crate) fn opened_at(self, place: Option<Point<Pixels>>) -> Self {
        Self {
            anchor: place.map(|place| Bounds::new(place, Size::default())),
            ..self
        }
    }

    /// It stays where the anchor was at first, until the window has another size.
    pub(crate) fn stays_at(self, first: First) -> Self {
        Self {
            first: Some(first),
            ..self
        }
    }

    /// Where the other one starts, and not centered.
    pub(crate) fn at_start(self) -> Self {
        let spot = Spot {
            align: Align::Start,
            ..self.spot
        };
        Self { spot, ..self }
    }
}

/// Puts `content` beside a place in the window. Call it while elements are being placed.
pub(crate) fn draw_beside(
    spot: Spot,
    anchor: Bounds<Pixels>,
    mut content: AnyElement,
    window: &mut Window,
    cx: &mut App,
) {
    let any = AvailableSpace::MaxContent;
    let natural = content.layout_as_root(gpui::size(any, any), window, cx);
    // Texts that wrap because it can't get wider are only as high as they are if the width is
    // known.
    let width = AvailableSpace::Definite(natural.width);
    let size = content.layout_as_root(gpui::size(width, any), window, cx);
    let place = spot.place(anchor, size, window.viewport_size());
    cover(Bounds::new(place, size), radius::LG, cx);
    window.defer_draw(content, place, 1, None);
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
        let Some(make) = self.content.take() else {
            return;
        };
        let area = window.viewport_size();
        let first = self.first.as_ref().map(|first| {
            let known = first.get().filter(|(own, _)| *own == area);
            let (_, place) = known.unwrap_or((area, bounds));
            first.set(Some((area, place)));
            place
        });
        let bounds = self.anchor.or(first).unwrap_or(bounds);
        if let Some(mut behind) = self.behind.take() {
            behind.layout_as_root(area.map(AvailableSpace::Definite), window, cx);
            window.defer_draw(behind, Point::default(), 1, None);
        }
        let content = make(bounds, window, cx);
        draw_beside(self.spot, bounds, content, window, cx);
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
        let place = Spot::centered(side, px(8.)).place(anchor, content, WINDOW);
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

    /// As the original places the pickers below a message.
    #[test]
    fn a_picker_starts_where_its_button_does() {
        let spot = Spot {
            side: Side::Top,
            align: Align::Start,
            distance: px(5.),
            margin: px(16.),
            turns: false,
            uncounted: px(0.),
        };
        let content = size(px(260.), px(202.));
        let place = |x| {
            let button = Bounds::new(point(px(x), px(700.)), size(px(80.), px(28.)));
            spot.place(button, content, WINDOW)
        };
        assert_eq!(place(300.), point(px(300.), px(493.)));
        assert_eq!(place(1100.).x, px(924.));
        assert_eq!(place(4.).x, px(16.));
        let button = Bounds::new(point(px(300.), px(700.)), size(px(80.), px(28.)));
        assert_eq!(spot.room(button, WINDOW), px(679.));
    }
}
