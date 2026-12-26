//! That the user did something in the window, wherever that was.

use gpui::prelude::*;
use gpui::{
    App, MouseDownEvent, MouseEvent, ScrollEvent, TouchDragEvent, WeakEntity, Window, canvas,
};

use crate::shell::Shell;

/// The user pressed, typed or scrolled. A mouse that only moves says nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Active;

/// Hears presses and scrolling before anything that could keep them to itself.
pub(crate) fn hear(shell: WeakEntity<Shell>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            hear_each::<MouseDownEvent>(&shell, window);
            hear_each::<ScrollEvent>(&shell, window);
            hear_each::<TouchDragEvent>(&shell, window);
        },
    )
    .absolute()
    .size_0()
}

/// The keyboard on a screen writes without pressing a key.
pub(crate) fn wrote(window: &Window, cx: &mut App) {
    if let Some(shell) = window.root::<Shell>().flatten() {
        cx.defer(move |cx| shell.update(cx, |_, cx| cx.emit(Active)));
    }
}

fn hear_each<E: MouseEvent>(shell: &WeakEntity<Shell>, window: &mut Window) {
    let shell = shell.clone();
    window.on_mouse_event(move |_: &E, phase, _, cx| {
        if phase.capture() {
            // Without the shell nobody could hear it.
            let _ = shell.update(cx, |_, cx| cx.emit(Active));
        }
    });
}
