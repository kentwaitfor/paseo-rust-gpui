//! Two parts above each other, with an edge between them that can be moved.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollHandle, Task, Window, canvas, div, px, relative,
};
use paseo_ui::content::selectable;
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::{ActiveTheme, radius};

use crate::names;
use crate::panel::Panel;

/// How much of the height the upper part can take before somebody moves the edge.
const AT_FIRST: f32 = 0.5;
/// What each part keeps.
const LEAST: f32 = 0.1;
const HIGHLIGHT_DELAY: Duration = Duration::from_millis(150);
/// How far a finger goes before the edge follows it, and how far sideways before it never does.
const STARTS: Pixels = px(6.);
const FAILS: Pixels = px(12.);

pub(crate) struct Split {
    /// The most that the upper part takes of the height, from 0 to 1.
    share: f32,
    /// The same while the edge is moved.
    dragged: Option<f32>,
    held: Option<Held>,
    edge: Edge,
    height: Pixels,
    upper: ScrollHandle,
    lower: ScrollHandle,
}

#[derive(Clone, Copy)]
struct Held {
    from: Point<Pixels>,
    /// Where the edge was then.
    share: f32,
    /// Whether the edge follows already.
    moves: bool,
}

enum Edge {
    Plain,
    Waiting { _highlight: Task<()> },
    Highlighted,
}

/// The upper part never takes more than its content needs. If the edge is let go there or below, what
/// it could take before stays, and it grows with its content.
fn dropped(at: f32, before: f32, content: f32) -> f32 {
    if at < content {
        at
    } else {
        before.max(content)
    }
}

impl Split {
    pub(crate) fn new() -> Self {
        Self {
            share: AT_FIRST,
            dragged: None,
            held: None,
            edge: Edge::Plain,
            height: px(0.),
            upper: ScrollHandle::new(),
            lower: ScrollHandle::new(),
        }
    }

    const fn is_held(&self) -> bool {
        self.held.is_some()
    }

    fn press(&mut self, event: &MouseDownEvent, follows_at_once: bool) {
        if self.height > px(0.) {
            self.held = Some(Held {
                from: event.position,
                share: self.upper.bounds().size.height / self.height,
                moves: follows_at_once,
            });
        }
    }

    fn drag(&mut self, to: Point<Pixels>) {
        let Some(held) = &mut self.held else {
            return;
        };
        let moved = to - held.from;
        if !held.moves {
            if moved.y.abs() > STARTS {
                held.moves = true;
            } else if moved.x.abs() > FAILS {
                self.held = None;
                return;
            } else {
                return;
            }
        }
        let share = held.share + moved.y / self.height;
        self.dragged = Some(share.clamp(LEAST, 1. - LEAST));
    }

    fn release(&mut self) {
        self.held = None;
        if let Some(at) = self.dragged.take() {
            let content = self.upper.bounds().size.height + self.upper.max_offset().y;
            self.share = dropped(at, self.share, content / self.height);
        }
    }
}

impl Panel {
    /// The header of the lower part is there also while the lower part is not.
    pub(crate) fn draw_split(
        &self,
        upper: [AnyElement; 3],
        header: AnyElement,
        lower: Option<AnyElement>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let split = &self.split;
        let share = split.dragged.unwrap_or(split.share);
        let overview = div()
            .named(names::OVERVIEW)
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&split.upper)
            .map(|part| match lower {
                Some(_) => part.flex_grow_0().max_h(relative(share)),
                None => part.flex_1(),
            })
            .child(div().flex().flex_col().children(upper));
        let edge = match lower {
            Some(_) => self.separator(cx),
            None => div(),
        };
        // Over the header, as more of it can be pressed than can be seen.
        let edge = edge.absolute().top_0().left_0().right_0().h(px(1.));
        let edge = edge.bg(cx.theme().colors.border);
        div()
            .named(names::PANEL)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().colors.surface_sidebar)
            .when(split.is_held(), |panel| {
                panel.cursor(CursorStyle::ResizeRow)
            })
            .child(Self::follow(cx))
            .child(overview)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .pt(px(1.))
                    .child(header)
                    .child(edge),
            )
            .children(lower.map(|lower| {
                let texts = self.selection(cx);
                let scrolls = div()
                    .named(names::TIMELINE)
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&split.lower)
                    .child(lower);
                div()
                    .flex_1()
                    .min_h_0()
                    .child(selectable(texts, scrolls, cx))
            }))
    }

    fn separator(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let is_finger = Pointer::of(cx).is_finger();
        let is_lit = matches!(self.split.edge, Edge::Highlighted) || self.split.is_held();
        let press = cx.listener(move |panel, event, _, cx| {
            panel.split.press(event, !is_finger);
            cx.stop_propagation();
            cx.notify();
        });
        let handle = div().named(names::SEPARATOR).occlude().absolute();
        let handle = handle
            .cursor(CursorStyle::ResizeRow)
            .on_mouse_down(MouseButton::Left, press);
        let handle = if is_finger {
            let grip = div()
                .w(px(36.))
                .h(px(4.))
                .rounded(radius::SM)
                .bg(colors.foreground)
                .opacity(if is_lit { 0.3 } else { 0.12 });
            let handle = handle.left(relative(0.5)).ml(px(-44.)).top(px(-12.));
            let handle = handle.w(px(88.)).h(px(24.));
            handle.flex().items_center().justify_center().child(grip)
        } else {
            let hover = cx.listener(|panel, hovered: &bool, _, cx| {
                panel.point_at_separator(*hovered, cx);
            });
            let handle = handle.left_0().right_0().top(px(-5.)).h(px(10.));
            handle.on_hover(hover)
        };
        let light = is_lit.then(|| {
            div()
                .named(names::SEPARATOR_LINE)
                .absolute()
                .left_0()
                .right_0()
                .top(px(-1.))
                .h(px(3.))
                .bg(colors.accent)
        });
        div().children(light).child(handle)
    }

    fn point_at_separator(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.split.edge = if hovered {
            let wait = cx.background_executor().timer(HIGHLIGHT_DELAY);
            Edge::Waiting {
                _highlight: cx.spawn(async move |panel, cx| {
                    wait.await;
                    // It may be gone by then.
                    let _ = panel.update(cx, |panel, cx| {
                        panel.split.edge = Edge::Highlighted;
                        cx.notify();
                    });
                }),
            }
        } else {
            Edge::Plain
        };
        cx.notify();
    }

    /// Follows the pointer wherever it goes while it holds the edge, and measures the height.
    fn follow(cx: &Context<Self>) -> impl IntoElement + use<> {
        let (measured, moved, released) = (cx.entity(), cx.entity(), cx.entity());
        canvas(
            move |bounds, _, cx| {
                measured.update(cx, |panel, _| panel.split.height = bounds.size.height);
            },
            move |_, (), window: &mut Window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() && moved.read(cx).split.is_held() {
                        moved.update(cx, |panel, cx| {
                            panel.split.drag(event.position);
                            cx.notify();
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && released.read(cx).split.is_held() {
                        released.update(cx, |panel, cx| {
                            panel.split.release();
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::dropped;

    #[test]
    fn an_edge_below_the_content_leaves_room_to_grow() {
        assert_eq!(dropped(0.3, 0.5, 0.4), 0.3);
        assert_eq!(dropped(0.6, 0.5, 0.4), 0.5);
        assert_eq!(dropped(0.6, 0.3, 0.4), 0.4);
    }
}
