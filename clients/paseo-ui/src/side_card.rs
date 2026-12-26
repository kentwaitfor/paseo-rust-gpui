//! A card at the right of something that the mouse is on, for more about it. The mouse can go over
//! to it.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, Bounds, Div, MouseExitEvent, MouseMoveEvent, Pixels, Point,
    Stateful, Window, canvas, div, point, px,
};

use crate::floating::{Align, Side, Spot, beside_made};
use crate::theme::{ActiveTheme, radius};

/// How long the mouse may be away before it goes.
pub const GRACE: Duration = Duration::from_millis(100);
pub const FADE: Duration = Duration::from_millis(80);
const SPOT: Spot = Spot {
    side: Side::Right,
    align: Align::Start,
    distance: px(4.),
    margin: px(8.),
    turns: true,
    uncounted: px(0.),
};

/// Make it a child of what the mouse is on, which has to be `relative`. `count` is another one for
/// each card that opens. `moved` hears whether the mouse is on one of the two or between them, each
/// time it moves. `place` gets where the first of them is. Nothing can be done with a card that is `leaving`, which takes [`FADE`].
pub fn side_card(
    count: usize,
    is_leaving: bool,
    card: Stateful<Div>,
    place: Rc<Cell<Bounds<Pixels>>>,
    moved: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    beside_made(SPOT, move |anchor, _, cx| {
        place.set(anchor);
        let theme = cx.theme();
        let shadow = gpui::BoxShadow {
            color: gpui::black().opacity(0.2),
            offset: point(px(0.), px(4.)),
            // GPUI's is how far half of it reaches, and that of a browser is twice as much.
            blur_radius: px(4.),
            spread_radius: px(0.),
            inset: false,
        };
        let card = card
            .relative()
            .rounded(radius::LG)
            .border_1()
            .border_color(theme.colors.border_accent)
            .bg(theme.colors.surface1)
            .shadow(vec![shadow])
            .when(!is_leaving, |card| {
                card.occlude().child(follow_mouse(anchor, moved))
            });
        let id = (if is_leaving { "leave" } else { "come" }, count);
        let fade = Animation::new(FADE);
        div()
            .child(card)
            .with_animation(id, fade, move |card, part| {
                card.opacity(if is_leaving { 1. - part } else { part })
            })
            .into_any_element()
    })
}

fn follow_mouse(
    anchor: Bounds<Pixels>,
    moved: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let moved = Rc::new(moved);
    let paint = move |card: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let left = moved.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.capture() {
                moved(is_near(event.position, anchor, card), window, cx);
            }
        });
        window.on_mouse_event(move |_: &MouseExitEvent, phase, window, cx| {
            if phase.capture() {
                left(false, window, cx);
            }
        });
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}

/// On one of them, or in the strip between them, which is as high as both together.
fn is_near(mouse: Point<Pixels>, anchor: Bounds<Pixels>, card: Bounds<Pixels>) -> bool {
    let (left, right) = (
        anchor.right().min(card.right()),
        anchor.left().max(card.left()),
    );
    let (top, bottom) = (
        anchor.top().min(card.top()),
        anchor.bottom().max(card.bottom()),
    );
    let is_between =
        (left..=right).contains(&mouse.x) && (top..=bottom).contains(&mouse.y) && left < right;
    is_between || anchor.contains(&mouse) || card.contains(&mouse)
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    #[test]
    fn the_mouse_can_go_from_one_to_the_other() {
        let place = |x, y, width, height| Bounds {
            origin: point(px(x), px(y)),
            size: size(px(width), px(height)),
        };
        let (row, card) = (place(8., 100., 300., 36.), place(312., 100., 260., 130.));
        let near = |x, y| is_near(point(px(x), px(y)), row, card);
        assert!(near(20., 110.));
        assert!(near(310., 200.), "between them, below the row");
        assert!(near(400., 220.));
        assert!(!near(300., 150.), "below the row");
        assert!(!near(310., 90.));
    }
}
