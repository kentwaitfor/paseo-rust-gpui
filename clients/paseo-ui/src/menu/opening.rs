//! How people ask for the menu of something.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, DispatchPhase, Hitbox, HitboxBehavior, LongPressEvent, MouseButton, Pixels, Point,
    TouchPhase, Window, canvas,
};

/// Hears a finger that rests on a place of the window. `open` tells whether it did something there.
/// Then lifting the finger presses nothing.
pub(crate) fn on_long_press(
    hitbox: Hitbox,
    window: &mut Window,
    open: impl Fn(Point<Pixels>, &mut Window, &mut App) -> bool + 'static,
) {
    window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble
            && event.phase == TouchPhase::Started
            && hitbox.is_hovered(window)
            && open(event.position, window, cx)
        {
            cx.stop_propagation();
            window.prevent_default();
        }
    });
}

pub trait AsksForMenu: InteractiveElement + ParentElement + Sized {
    /// Calls `open` for the right button of the mouse and for a finger that rests here, with the
    /// place in the window. Something in here can have a menu of its own if it is added after this.
    fn on_menu(self, open: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        let open = Rc::new(open);
        let by_finger = open.clone();
        let ear = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                on_long_press(hitbox, window, move |at, window, cx| {
                    by_finger(at, window, cx);
                    true
                });
            },
        );
        self.on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            open(event.position, window, cx);
        })
        .child(ear.absolute().inset_0())
    }
}

impl<E: InteractiveElement + ParentElement> AsksForMenu for E {}
