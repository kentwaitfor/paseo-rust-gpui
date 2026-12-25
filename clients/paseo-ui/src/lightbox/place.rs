//! Where a picture is that fills the window, and how large. The numbers are those of the original.

use gpui::{Bounds, Pixels, Point, Size, point, px, size};

/// Around a picture that is not made larger.
const PADDING: Pixels = px(16.);
/// It is no larger than this until somebody makes it larger.
const MOST: Size<Pixels> = size(px(960.), px(640.));
pub(super) const LEAST_SCALE: f32 = 1.;
pub(super) const MOST_SCALE: f32 = 8.;

/// How somebody looks at the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Look {
    /// One is as large as it is at first.
    pub(super) scale: f32,
    /// From the middle of the area.
    pub(super) offset: Point<Pixels>,
}

impl Look {
    pub(super) const FIRST: Self = Self {
        scale: 1.,
        offset: point(px(0.), px(0.)),
    };
}

/// The area for a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stage {
    area: Size<Pixels>,
    /// How large the picture is at first.
    fitted: Size<Pixels>,
}

fn clamped(offset: Pixels, most: Pixels) -> Pixels {
    offset.min(most).max(-most)
}

impl Stage {
    /// `aspect` is how wide the picture is if it is one high.
    pub(super) fn new(area: Size<Pixels>, aspect: f32) -> Self {
        let room = |area: Pixels, most: Pixels| (area - PADDING * 2.).min(most).max(px(0.));
        let room = size(room(area.width, MOST.width), room(area.height, MOST.height));
        let fitted = size(
            room.width.min(room.height * aspect),
            room.height.min(room.width / aspect),
        );
        Self { area, fitted }
    }

    fn middle(&self) -> Point<Pixels> {
        point(self.area.width / 2., self.area.height / 2.)
    }

    /// How far the picture can go to each side.
    fn reach(&self, scale: f32) -> Point<Pixels> {
        let over = self.fitted.map(|length| length * scale) - self.area;
        point(
            (over.width / 2.).max(px(0.)),
            (over.height / 2.).max(px(0.)),
        )
    }

    /// Whether some of the picture is outside the area.
    pub(super) fn can_move(&self, scale: f32) -> bool {
        let reach = self.reach(scale);
        reach.x > px(0.) || reach.y > px(0.)
    }

    fn within(&self, look: Look) -> Look {
        let scale = look.scale.clamp(LEAST_SCALE, MOST_SCALE);
        let reach = self.reach(scale);
        Look {
            scale,
            offset: point(
                clamped(look.offset.x, reach.x),
                clamped(look.offset.y, reach.y),
            ),
        }
    }

    pub(super) fn moved(&self, look: Look, by: Point<Pixels>) -> Look {
        self.within(Look {
            offset: look.offset + by,
            ..look
        })
    }

    /// What is at a point of the area stays there.
    pub(super) fn scaled(&self, look: Look, by: f32, at: Point<Pixels>) -> Look {
        let scale = (look.scale * by).clamp(LEAST_SCALE, MOST_SCALE);
        let at = at - self.middle();
        let offset = at - (at - look.offset) * (scale / look.scale);
        self.within(Look { scale, offset })
    }

    pub(super) fn scaled_from_middle(&self, look: Look, by: f32) -> Look {
        self.scaled(look, by, self.middle())
    }

    /// Where the picture is in the area.
    pub(super) fn picture(&self, look: Look) -> Bounds<Pixels> {
        let whole = self.fitted.map(|length| length * look.scale);
        Bounds::centered_at(self.middle() + look.offset, whole)
    }
}

/// How much larger or smaller one turn of the wheel makes it.
pub(super) fn turned(down: Pixels) -> f32 {
    (f32::from(down) * -0.01).exp().clamp(0.8, 1.25)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As in the original's test: 800 by 400 in an area of 800 by 600.
    const STAGE: Stage = Stage {
        area: size(px(800.), px(600.)),
        fitted: size(px(800.), px(400.)),
    };

    fn look(scale: f32, x: f32, y: f32) -> Look {
        let offset = point(px(x), px(y));
        Look { scale, offset }
    }

    #[test]
    fn it_fits_into_the_area_and_is_not_too_large() {
        let fitted = |width, height, aspect| {
            let Size { width, height } = Stage::new(size(px(width), px(height)), aspect).fitted;
            (f32::from(width), f32::from(height))
        };
        assert_eq!(fitted(1440., 900., 1.5), (960., 640.));
        assert_eq!(fitted(1440., 900., 0.5), (320., 640.));
        assert_eq!(fitted(390., 844., 2.), (358., 179.));
        assert_eq!(fitted(20., 20., 2.), (0., 0.));
    }

    #[test]
    fn it_goes_no_further_than_its_edges() {
        let moved = STAGE.moved(look(2., 0., 0.), point(px(900.), px(-900.)));
        assert_eq!(moved, look(2., 400., -100.));
        assert_eq!(STAGE.within(look(0.5, 200., -200.)), Look::FIRST);
    }

    #[test]
    fn what_is_below_the_mouse_stays_there() {
        let larger = STAGE.scaled(Look::FIRST, 2., point(px(600.), px(300.)));
        assert_eq!(larger, look(2., -200., 0.));
        assert_eq!(STAGE.scaled(Look::FIRST, 100., STAGE.middle()).scale, 8.);
    }

    #[test]
    fn it_moves_only_if_some_of_it_is_outside() {
        let can = |scale, width, height| {
            let fitted = size(px(width), px(height));
            Stage { fitted, ..STAGE }.can_move(scale)
        };
        assert!(!can(1., 800., 400.));
        assert!(!can(1.25, 600., 400.));
        assert!(can(1.25, 800., 400.));
        assert!(can(1.25, 400., 500.));
    }

    #[test]
    fn one_turn_of_the_wheel_does_not_do_too_much() {
        assert_eq!(turned(px(-100.)), 1.25);
        assert_eq!(turned(px(100.)), 0.8);
        assert_eq!(turned(px(0.)), 1.);
    }
}
