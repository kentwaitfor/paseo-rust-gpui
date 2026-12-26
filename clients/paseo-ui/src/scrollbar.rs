//! The bar that shows where one is in something that scrolls.

use gpui::prelude::*;
use gpui::{
    App, DispatchPhase, Div, ElementId, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels,
    ScrollHandle, Stateful, Window, canvas, div, point, px,
};

use crate::names::{self, Named};
use crate::theme::{ActiveTheme, Theme, radius};

const SHORTEST: Pixels = px(36.);
const WIDTH: Pixels = px(8.);
const THUMB: Pixels = px(4.);
/// How wide it is for the mouse.
const GRAB: Pixels = px(12.);

/// All lengths of something that is longer than its view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    pub thumb: Pixels,
    pub top: Pixels,
    /// How far the content and the thumb can go.
    most: Pixels,
    room: Pixels,
}

impl Bar {
    /// `None` if there is nothing to scroll. `most` is how far the content can go.
    pub fn new(view: Pixels, most: Pixels, offset: Pixels) -> Option<Self> {
        if view <= px(0.) || most <= px(0.) {
            return None;
        }
        let thumb = (view * (view / (view + most))).max(SHORTEST).min(view);
        let room = view - thumb;
        let top = room * (offset.clamp(px(0.), most) / most);
        Some(Self {
            thumb,
            top,
            most,
            room,
        })
    }

    /// Where the content is after the thumb was dragged so far.
    pub fn offset_after(self, start: Pixels, dragged: Pixels) -> Pixels {
        let moved = if self.room > px(0.) {
            dragged * (self.most / self.room)
        } else {
            px(0.)
        };
        (start + moved).clamp(px(0.), self.most)
    }

    /// The thumb, to be put into [`track`].
    pub fn draw(self, is_held: bool, theme: &Theme) -> Stateful<Div> {
        let name = names::SCROLLBAR_GRAB;
        let resting = gpui::Hsla::from(theme.colors.foreground_extra_muted).opacity(0.4);
        let active = theme.colors.foreground_muted;
        let thumb = div()
            .w(THUMB)
            .h_full()
            .rounded(radius::FULL)
            .bg(resting)
            .when(is_held, |thumb| thumb.bg(active))
            .group_hover(name.as_str().to_owned(), move |style| style.bg(active));
        div()
            .absolute()
            .top(self.top)
            .right((WIDTH - GRAB) / 2.)
            .w(GRAB)
            .h(self.thumb)
            .flex()
            .justify_center()
            .group(name.as_str().to_owned())
            .map(|grab| {
                if is_held {
                    grab.cursor_grabbing()
                } else {
                    grab.cursor_grab()
                }
            })
            .child(thumb)
            .named(name)
    }
}

pub fn track() -> Stateful<Div> {
    div()
        .absolute()
        .top_0()
        .right_0()
        .bottom_0()
        .w(WIDTH)
        .named(names::SCROLLBAR)
}

/// The bar over something that GPUI scrolls. It has to be drawn after it, in the same place.
#[derive(IntoElement)]
pub struct Over {
    id: ElementId,
    content: ScrollHandle,
}

impl Over {
    pub fn new(id: impl Into<ElementId>, content: ScrollHandle) -> Self {
        Self {
            id: id.into(),
            content,
        }
    }
}

/// Where the thumb was taken, and how far the content was scrolled then.
type Held = Option<(Pixels, Pixels)>;

impl RenderOnce for Over {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let held = window.use_keyed_state(self.id, cx, |_, _| Held::None);
        let content = self.content;
        let bar = |content: &ScrollHandle| {
            let (view, most) = (content.bounds().size.height, content.max_offset().y);
            Bar::new(view, most, -content.offset().y)
        };
        let shown = (held.clone(), content.clone());
        canvas(
            // Only now it is known how long the content is.
            move |place, window, cx| {
                let (held, content) = shown;
                let bar = bar(&content)?;
                let is_held = held.read(cx).is_some();
                let thumb = bar.draw(is_held, cx.theme()).on_mouse_down(
                    MouseButton::Left,
                    move |event, _, cx| {
                        cx.stop_propagation();
                        let from = (event.position.y, -content.offset().y);
                        held.update(cx, |held, cx| {
                            *held = Some(from);
                            cx.notify();
                        });
                    },
                );
                let track = div().size_full().relative().child(track().child(thumb));
                let mut track = track.into_any_element();
                track.prepaint_as_root(place.origin, place.size.into(), window, cx);
                Some(track)
            },
            move |_, track, window, cx| {
                if let Some(mut track) = track {
                    track.paint(window, cx);
                }
                let (moved, dragged) = (held.clone(), content);
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    let Some((from, start)) = *moved.read(cx) else {
                        return;
                    };
                    if phase == DispatchPhase::Capture
                        && let Some(bar) = bar(&dragged)
                    {
                        let to = bar.offset_after(start, event.position.y - from);
                        dragged.set_offset(point(dragged.offset().x, -to));
                        window.refresh();
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && held.read(cx).is_some() {
                        held.update(cx, |held, cx| {
                            *held = None;
                            cx.notify();
                        });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_shows_how_much_there_is() {
        assert_eq!(Bar::new(px(100.), px(0.), px(0.)), None);
        let bar = Bar::new(px(100.), px(100.), px(50.)).unwrap();
        assert_eq!((bar.thumb, bar.top), (px(50.), px(25.)));
        assert_eq!(bar.offset_after(px(50.), px(25.)), px(100.));
        assert_eq!(bar.offset_after(px(50.), px(-10.)), px(30.));

        let long = Bar::new(px(100.), px(9900.), px(9900.)).unwrap();
        assert_eq!((long.thumb, long.top), (px(36.), px(64.)));
    }
}
