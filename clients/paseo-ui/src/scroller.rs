//! What scrolls sideways below a sidebar that can be swiped in.

use gpui::prelude::*;
use gpui::{App, Div, Global, HitboxBehavior, ScrollEvent, ScrollSource, TouchPhase, canvas, div};

/// Whether something below the finger wants its sideways movement.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kept {
    No,
    /// Something that scrolls sideways.
    Sideways,
    /// Something over everything.
    All,
}

impl Global for Kept {}

/// Lets `content`, which scrolls sideways, keep the fingers that start on it. In Paseo's phone app
/// they never move the sidebar, also when there is nothing left to scroll. On its web page a finger
/// at the window's edge still does.
pub fn sideways(content: impl IntoElement) -> Div {
    let area = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                let starts =
                    event.source == ScrollSource::Touch && event.touch_phase == TouchPhase::Started;
                if phase.capture() && starts && hitbox.is_hovered_at(event.position, window) {
                    cx.set_global(Kept::Sideways);
                }
            });
        },
    );
    div()
        .relative()
        .child(area.absolute().size_full())
        .child(content)
}

/// Before anything below a new finger was asked.
pub(crate) fn forget(cx: &mut App) {
    cx.set_global(Kept::No);
}

/// Something covers the window, and a finger on it moves nothing below.
pub(crate) fn keep_all(cx: &mut App) {
    cx.set_global(Kept::All);
}

/// `sideways` is whether what scrolls sideways keeps its fingers.
pub(crate) fn is_kept(sideways: bool, cx: &App) -> bool {
    match cx.try_global::<Kept>() {
        Some(Kept::All) => true,
        Some(Kept::Sideways) => sideways,
        Some(Kept::No) | None => false,
    }
}
