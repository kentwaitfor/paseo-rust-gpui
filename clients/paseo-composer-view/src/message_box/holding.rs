//! A long press on the button that sends. It sends the other way, like Return with Command.

use std::time::Duration;

use gpui::{
    DispatchPhase, HitboxBehavior, LongPressEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Task, TouchPhase, canvas,
};

use super::*;

/// As a finger has to stay for GPUI.
const LONG: Duration = Duration::from_millis(500);

/// The mouse on the button.
#[derive(Default)]
pub(super) enum Hold {
    #[default]
    None,
    /// It is down, and this ends when that is a long press.
    Down { _timer: Task<()> },
    /// It was a long press, so letting go is no click.
    Long,
}

impl Hold {
    /// Whether a click is only the end of a long press.
    pub(super) fn end(&mut self) -> bool {
        matches!(mem::take(self), Self::Long)
    }
}

impl MessageBox {
    fn begin_hold(&mut self, window: &Window, cx: &mut Context<Self>) {
        let timer = cx.spawn_in(window, async move |own, cx| {
            cx.background_executor().timer(LONG).await;
            // The box may be gone by then.
            let _ = own.update_in(cx, |own, window, cx| {
                own.hold = Hold::None;
                if own.send_otherwise(window, cx) {
                    own.hold = Hold::Long;
                }
            });
        });
        self.hold = Hold::Down { _timer: timer };
    }

    /// The mouse went up, or away from the button.
    fn stop_hold(&mut self) {
        if matches!(self.hold, Hold::Down { .. }) {
            self.hold = Hold::None;
        }
    }

    /// False if there is nothing to send.
    fn send_otherwise(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let sends = self.button(cx) == Button::Send;
        if sends {
            let when = self.feed.situation.send_otherwise();
            self.submit(when, window, cx);
        }
        sends
    }

    /// Lies on the button and notices how long it is pressed.
    pub(super) fn draw_hold(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let own = cx.weak_entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let (down, moved, up) = (own.clone(), own.clone(), own.clone());
                let place = hitbox.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    let is_left = event.button == MouseButton::Left;
                    if phase == DispatchPhase::Bubble && is_left && place.is_hovered(window) {
                        let _ = down.update(cx, |own, cx| own.begin_hold(window, cx));
                    }
                });
                let place = hitbox.clone();
                window.on_mouse_event(move |_: &MouseMoveEvent, _, window, cx| {
                    if !place.is_hovered(window) {
                        let _ = moved.update(cx, |own, _| own.stop_hold());
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    let _ = up.update(cx, |own, _| own.stop_hold());
                });
                window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                    let starts = event.phase == TouchPhase::Started;
                    if phase != DispatchPhase::Bubble || !starts || !hitbox.is_hovered(window) {
                        return;
                    }
                    let sends = own.update(cx, |own, cx| own.send_otherwise(window, cx));
                    if sends.unwrap_or(false) {
                        // Then GPUI makes no tap of it.
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .size_full()
        .top_0()
        .left_0()
    }
}
