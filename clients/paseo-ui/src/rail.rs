//! A tree beside what it is about. Its edge can be moved.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyView, Context, CursorStyle, EventEmitter, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Task, Window, canvas, div, px,
};

use crate::names::{Name, Named};
use crate::pointer::Pointer;
use crate::theme::ActiveTheme;

const LEAST: Pixels = px(180.);
const MOST: Pixels = px(600.);
/// What the other side keeps, as long as the tree has its least width.
const LEAST_CONTENT: Pixels = px(240.);
/// How far the pointer goes before the edge follows it.
const STARTS: Pixels = px(6.);
/// A finger that goes so far up or down first scrolls.
const FAILS: Pixels = px(12.);
const HIGHLIGHT_DELAY: Duration = Duration::from_millis(100);

/// The edge was moved and let go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resized(pub Pixels);

/// The content on the left and the tree on the right.
pub struct Rail {
    name: Name,
    content: AnyView,
    tree: AnyView,
    asked: Pixels,
    /// None before it was drawn.
    room: Option<Pixels>,
    held: Option<Held>,
    edge: Edge,
}

#[derive(Debug, Clone, Copy)]
enum Held {
    Pressed(Point<Pixels>),
    Moving { from: Pixels, width: Pixels },
}

enum Edge {
    Plain,
    Waiting { _highlight: Task<()> },
    Highlighted,
}

impl EventEmitter<Resized> for Rail {}

impl Rail {
    /// The names of its parts begin with `name`.
    pub fn new(name: Name, content: AnyView, tree: AnyView, width: Pixels) -> Self {
        Self {
            name,
            content,
            tree,
            asked: width,
            room: None,
            held: None,
            edge: Edge::Plain,
        }
    }

    pub fn set_width(&mut self, width: Pixels, cx: &mut Context<Self>) {
        if self.held.is_none() && self.asked != width {
            self.asked = width;
            cx.notify();
        }
    }

    fn width(&self, window: &Window) -> Pixels {
        let room = self.room.unwrap_or(window.viewport_size().width);
        fitting(self.asked, room)
    }

    fn press(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.held = Some(Held::Pressed(event.position));
        cx.stop_propagation();
        cx.notify();
    }

    fn drag(&mut self, to: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        match self.held {
            None => return,
            Some(Held::Pressed(at)) => {
                let moved = to - at;
                if moved.x.abs() > STARTS {
                    self.held = Some(Held::Moving {
                        from: to.x,
                        width: self.width(window),
                    });
                } else if moved.y.abs() > FAILS {
                    self.held = None;
                } else {
                    return;
                }
            }
            Some(Held::Moving { from, width }) => {
                let room = self.room.unwrap_or(window.viewport_size().width);
                self.asked = fitting(width + from - to.x, room);
            }
        }
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(Held::Moving { .. }) = self.held.take() {
            cx.emit(Resized(self.asked));
        }
        cx.notify();
    }

    fn hover(&mut self, hovered: &bool, _: &mut Window, cx: &mut Context<Self>) {
        self.edge = if *hovered {
            let wait = cx.background_executor().timer(HIGHLIGHT_DELAY);
            Edge::Waiting {
                _highlight: cx.spawn(async move |rail, cx| {
                    wait.await;
                    // It may be gone by then.
                    let _ = rail.update(cx, |rail, cx| {
                        rail.edge = Edge::Highlighted;
                        cx.notify();
                    });
                }),
            }
        } else {
            Edge::Plain
        };
        cx.notify();
    }

    fn handle(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let color = cx.theme().colors.foreground;
        let handle = div()
            .named(Name::of(self.name.as_str(), "resize-handle"))
            .occlude()
            .cursor(CursorStyle::ResizeColumn)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press));
        let place = div().absolute().top_0().bottom_0().left_0();
        if Pointer::of(cx).is_finger() {
            let grip = div()
                .w(px(4.))
                .h(px(36.))
                .rounded(px(2.))
                .bg(color)
                .opacity(if self.held.is_some() { 0.3 } else { 0. });
            let handle = handle.w_full().h(px(88.)).flex().items_center().pl(px(2.));
            return place
                .w(px(24.))
                .flex()
                .items_center()
                .child(handle.child(grip));
        }
        let line = matches!(self.edge, Edge::Highlighted) || self.held.is_some();
        let line = line.then(|| {
            let line = div().absolute().top_0().bottom_0().left_0().w(px(1.));
            line.bg(color).opacity(0.25)
        });
        place.w(px(5.)).child(
            handle
                .size_full()
                // The original shows nothing there either.
                .tab_index(0)
                .on_hover(cx.listener(Self::hover))
                .children(line),
        )
    }

    /// Follows the pointer wherever it goes while it holds the edge, and measures the room.
    fn follow(cx: &Context<Self>) -> impl IntoElement + use<> {
        let (measured, moved) = (cx.entity(), cx.entity());
        canvas(
            move |bounds, _, cx| {
                measured.update(cx, |rail, cx| {
                    if rail.room != Some(bounds.size.width) && bounds.size.width > px(0.) {
                        rail.room = Some(bounds.size.width);
                        let rail = cx.entity();
                        cx.defer(move |cx| rail.update(cx, |_, cx| cx.notify()));
                    }
                });
            },
            move |_, (), window, _| {
                let released = moved.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() && moved.read(cx).held.is_some() {
                        moved.update(cx, |rail, cx| rail.drag(event.position, window, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && released.read(cx).held.is_some() {
                        released.update(cx, |rail, cx| rail.release(cx));
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}

/// The width of the tree where both sides have so much `room`.
fn fitting(asked: Pixels, room: Pixels) -> Pixels {
    let most = LEAST.max(room - LEAST_CONTENT);
    asked.min(MOST).max(LEAST).min(most)
}

impl Render for Rail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let part = |name| Name::of(self.name.as_str(), name);
        div()
            .named(self.name.clone())
            .relative()
            .size_full()
            .flex()
            .when(self.held.is_some(), |rail| {
                rail.cursor(CursorStyle::ResizeColumn)
            })
            .child(Self::follow(cx))
            .child(
                div()
                    .named(part("content"))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.content.clone()),
            )
            .child(
                div()
                    .named(part("tree"))
                    .relative()
                    .flex_none()
                    .w(self.width(window))
                    .h_full()
                    .border_l_1()
                    .border_color(cx.theme().colors.border)
                    .child(self.tree.clone())
                    .child(self.handle(cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_keep_some_room() {
        assert_eq!(fitting(px(220.), px(900.)), px(220.));
        assert_eq!(fitting(px(50.), px(900.)), LEAST);
        assert_eq!(fitting(px(700.), px(900.)), MOST);
        assert_eq!(fitting(px(500.), px(600.)), px(360.));
        assert_eq!(fitting(px(500.), px(300.)), LEAST);
    }
}
