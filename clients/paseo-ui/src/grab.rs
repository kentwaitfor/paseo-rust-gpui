//! Parts of the window by which a person moves it or changes its size.
//!
//! The desktop then takes the mouse. On X11 it would keep it after a click so short that its end
//! comes before the desktop hears of the start. So there it starts only when the mouse moves.

use gpui::prelude::*;
use gpui::{
    Div, Global, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ResizeEdge, Window,
    canvas,
};

/// What the mouse holds since it went down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grab {
    Window,
    Edge(ResizeEdge),
}

struct Grabbed(Grab);

impl Global for Grabbed {}

/// Lets a person move the window by an empty part of its top, and fill the screen with it.
pub(crate) fn moves_window(part: Div) -> Div {
    part.on_mouse_down(
        MouseButton::Left,
        |event: &MouseDownEvent, window, cx| match event.click_count {
            // GPUI does nothing there by itself.
            2 if cfg!(target_os = "linux") => window.zoom_window(),
            2 => window.titlebar_double_click(),
            _ if cfg!(target_os = "macos") => window.start_window_move(),
            _ => cx.set_global(Grabbed(Grab::Window)),
        },
    )
}

pub(crate) fn resizes_window(part: Div, edge: ResizeEdge) -> Div {
    part.on_mouse_down(MouseButton::Left, move |_, _, cx| {
        cx.stop_propagation();
        cx.set_global(Grabbed(Grab::Edge(edge)));
    })
}

/// Sees the mouse in the whole window, as it may have left the edge with its first movement.
pub(crate) fn follow_mouse() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, (), window: &mut Window, _| {
            window.on_mouse_event(|event: &MouseMoveEvent, phase, window, cx| {
                if !phase.capture() || !cx.has_global::<Grabbed>() {
                    return;
                }
                let grab = cx.remove_global::<Grabbed>().0;
                match grab {
                    _ if !event.dragging() => {}
                    Grab::Window => window.start_window_move(),
                    Grab::Edge(edge) => window.start_window_resize(edge),
                }
            });
            window.on_mouse_event(|_: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && cx.has_global::<Grabbed>() {
                    cx.remove_global::<Grabbed>();
                }
            });
        },
    )
    .absolute()
    .size_0()
}
