//! Draws the panes of a workspace beside and below each other, with dividers to drag.
//!
//! What is in a pane comes from outside.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Along, AnyElement, AnyView, Axis, Context, CursorStyle, EventEmitter, FocusHandle, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, Subscription, Task, Window,
    canvas, div, px,
};
use paseo_ui::control;
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::{Direction, GroupId, Node, PaneGroup, PaneId, moved};

use crate::names;

/// How long the mouse stays on a divider until that shows.
const HIGHLIGHT_DELAY: Duration = Duration::from_millis(150);
const LINE: Pixels = px(1.);

#[derive(Debug, Clone, PartialEq)]
pub enum PanesEvent {
    /// The user went into this pane.
    Focused(PaneId),
    /// The user let go of a divider of this group.
    Resized { group: GroupId, shares: Vec<f64> },
}

/// The divider behind a part of a group.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Divider {
    group: GroupId,
    at: usize,
}

/// The mouse is on a divider.
struct Hover {
    on: Divider,
    shows: bool,
    _show: Task<()>,
}

struct Drag {
    divider: Divider,
    axis: Axis,
    from: Point<Pixels>,
    /// How long the group is.
    length: Pixels,
    shares: Vec<f64>,
    /// `None` until it moves.
    now: Option<Vec<f64>>,
}

struct Shown {
    content: AnyView,
    focus: FocusHandle,
    _focused: Subscription,
}

pub struct PanesView {
    root: Option<Node>,
    /// The pane with the focus, as far as this knows.
    focused: Option<PaneId>,
    shown: BTreeMap<PaneId, Shown>,
    hover: Option<Hover>,
    drag: Option<Drag>,
    /// How long each group was when it was last drawn.
    lengths: Rc<RefCell<BTreeMap<GroupId, Pixels>>>,
}

impl EventEmitter<PanesEvent> for PanesView {}

const fn axis(direction: Direction) -> Axis {
    match direction {
        Direction::Row => Axis::Horizontal,
        Direction::Column => Axis::Vertical,
    }
}

impl PanesView {
    pub fn new() -> Self {
        Self {
            root: None,
            focused: None,
            shown: BTreeMap::new(),
            hover: None,
            drag: None,
            lengths: Rc::default(),
        }
    }

    /// Shows these panes with what is in them. A pane without a content is empty.
    pub fn show(
        &mut self,
        root: Node,
        focused: PaneId,
        mut contents: BTreeMap<PaneId, AnyView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shown.retain(|pane, _| contents.contains_key(pane));
        for (pane, shown) in &mut self.shown {
            if let Some(content) = contents.remove(pane) {
                shown.content = content;
            }
        }
        for (pane, content) in contents {
            let focus = cx.focus_handle();
            let own = pane.clone();
            let _focused = cx.on_focus_in(&focus, window, move |_, window, cx| {
                Self::visit(own.clone(), window, cx);
            });
            let shown = Shown {
                content,
                focus,
                _focused,
            };
            self.shown.insert(pane, shown);
        }
        self.root = Some(root);
        self.focused = Some(focused);
        cx.notify();
    }

    /// The user did something in this pane. Only a control does not take the focus there.
    fn visit(pane: PaneId, window: &Window, cx: &mut Context<Self>) {
        // By then a control knows that it has the focus.
        cx.defer_in(window, move |view, window, cx| {
            if !control::has_focus(window, cx) && view.focused.as_ref() != Some(&pane) {
                view.focused = Some(pane.clone());
                cx.emit(PanesEvent::Focused(pane));
            }
        });
    }

    fn hover(&mut self, divider: Divider, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            let wait = cx.background_executor().timer(HIGHLIGHT_DELAY);
            let _show = cx.spawn(async move |view, cx| {
                wait.await;
                // The window may be gone by then.
                let _ = view.update(cx, |view: &mut Self, cx| {
                    if let Some(hover) = &mut view.hover {
                        hover.shows = true;
                        cx.notify();
                    }
                });
            });
            self.hover = Some(Hover {
                on: divider,
                shows: false,
                _show,
            });
        } else if self.hover.as_ref().is_some_and(|hover| hover.on == divider) {
            self.hover = None;
        }
        cx.notify();
    }

    fn press(
        &mut self,
        divider: Divider,
        axis: Axis,
        shares: Vec<f64>,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let length = self.lengths.borrow().get(&divider.group).copied();
        let Some(length) = length.filter(|length| *length > px(0.)) else {
            return;
        };
        self.drag = Some(Drag {
            divider,
            axis,
            from: event.position,
            length,
            shares,
            now: None,
        });
        cx.notify();
    }

    fn drag(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        let by = to.along(drag.axis) - drag.from.along(drag.axis);
        let shares = moved(&drag.shares, drag.divider.at, f64::from(by / drag.length));
        drag.now = Some(shares);
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        if let Some(shares) = drag.now.filter(|shares| *shares != drag.shares) {
            let group = drag.divider.group;
            cx.emit(PanesEvent::Resized { group, shares });
        }
        cx.notify();
    }

    /// Follows the pointer wherever it goes while it holds a divider.
    fn follow_pointer(cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let moving = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        moving.update(cx, |view, cx| view.drag(event.position, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        view.update(cx, |view, cx| view.release(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn draw_node(&self, node: &Node, cx: &Context<Self>) -> AnyElement {
        match node {
            Node::Pane(pane) => self.draw_pane(pane, cx).into_any_element(),
            Node::Group(group) => self.draw_group(group, cx).into_any_element(),
        }
    }

    fn draw_pane(&self, pane: &PaneId, cx: &Context<Self>) -> impl IntoElement + use<> {
        let shown = self.shown.get(pane);
        let own = pane.clone();
        div()
            .named(names::pane(pane))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(cx.theme().colors.surface0)
            .when_some(shown, |pane, shown| {
                pane.track_focus(&shown.focus)
                    .capture_any_mouse_down(cx.listener(move |_, _, window, cx| {
                        Self::visit(own.clone(), window, cx);
                    }))
                    .child(shown.content.clone())
            })
    }

    fn draw_group(&self, group: &PaneGroup, cx: &Context<Self>) -> impl IntoElement + use<> {
        let axis = axis(group.direction());
        let drag = self.drag.as_ref();
        let drag = drag.filter(|drag| drag.divider.group == *group.id());
        let own = || group.parts().iter().map(|part| part.share).collect();
        let shares: Vec<f64> = drag.and_then(|drag| drag.now.clone()).unwrap_or_else(own);
        let line = || match axis {
            Axis::Horizontal => div().flex_none().w(LINE).h_full(),
            Axis::Vertical => div().flex_none().h(LINE).w_full(),
        };
        let space = |at: usize| {
            div()
                .flex_grow(shares.get(at).map_or(1., |share| *share as f32))
                .flex_shrink_1()
                .flex_basis(px(0.))
                .min_w_0()
                .min_h_0()
        };
        let stack = || {
            div().flex().size_full().map(|stack| match axis {
                Axis::Horizontal => stack.flex_row(),
                Axis::Vertical => stack.flex_col(),
            })
        };
        let parts = group.parts().iter().enumerate().flat_map(|(at, part)| {
            let gap = (at > 0).then(|| line().into_any_element());
            let part = space(at).child(self.draw_node(&part.node, cx));
            gap.into_iter().chain([part.into_any_element()])
        });
        // Over the panes, because the mouse can grab a divider on both sides of its line.
        let dividers = (0..shares.len()).flat_map(|at| {
            let divider = at.checked_sub(1).map(|at| {
                let divider = Divider {
                    group: group.id().clone(),
                    at,
                };
                let line = line().relative().bg(cx.theme().colors.border);
                self.draw_divider(line, divider, axis, shares.clone(), cx)
                    .into_any_element()
            });
            divider.into_iter().chain([space(at).into_any_element()])
        });
        let (lengths, id) = (Rc::clone(&self.lengths), group.id().clone());
        let measure = canvas(
            move |bounds, _, _| {
                lengths.borrow_mut().insert(id, bounds.size.along(axis));
            },
            |_, (), _, _| (),
        );
        div()
            .relative()
            .size_full()
            .child(measure.absolute().size_full())
            .child(stack().children(parts))
            .child(stack().absolute().top_0().left_0().children(dividers))
    }

    fn draw_divider(
        &self,
        line: gpui::Div,
        divider: Divider,
        axis: Axis,
        shares: Vec<f64>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let name = names::pane_divider(&divider.group, divider.at);
        let is_held = (self.drag.as_ref()).is_some_and(|drag| drag.divider == divider);
        let mut hover = self.hover.iter();
        let is_lit = is_held || hover.any(|hover| hover.shows && hover.on == divider);
        let held = divider.clone();
        let handle = div()
            .named(name)
            .role(Role::Splitter)
            .absolute()
            .occlude()
            .cursor(cursor(axis))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event, _, cx| {
                    view.press(held.clone(), axis, shares.clone(), event, cx);
                    cx.stop_propagation();
                }),
            );
        if Pointer::of(cx).is_finger() {
            let grip = div()
                .rounded(px(2.))
                .bg(colors.foreground)
                .opacity(if is_held { 0.3 } else { 0.12 });
            let handle = handle.flex().items_center().justify_center();
            // Around it, to hold it in the middle of the line.
            let middle = div().absolute().flex().items_center().justify_center();
            return match axis {
                Axis::Horizontal => line.child(
                    middle.top_0().bottom_0().left(px(-12.)).w(px(24.)).child(
                        handle
                            .relative()
                            .w(px(24.))
                            .h(px(88.))
                            .child(grip.w(px(4.)).h(px(36.))),
                    ),
                ),
                Axis::Vertical => line.child(
                    middle.left_0().right_0().top(px(-12.)).h(px(24.)).child(
                        handle
                            .relative()
                            .h(px(24.))
                            .w(px(88.))
                            .child(grip.h(px(4.)).w(px(36.))),
                    ),
                ),
            };
        }
        let light = div()
            .named(names::pane_divider_highlight(&divider.group, divider.at))
            .absolute()
            .bg(colors.accent);
        let handle = handle.on_hover(cx.listener(move |view, hovered, _, cx| {
            view.hover(divider.clone(), *hovered, cx);
        }));
        let (light, handle) = match axis {
            Axis::Horizontal => (
                light.top_0().bottom_0().left(px(-1.)).w(px(3.)),
                handle.top_0().bottom_0().left(px(-5.)).w(px(10.)),
            ),
            Axis::Vertical => (
                light.left_0().right_0().top(px(-1.)).h(px(3.)),
                handle.left_0().right_0().top(px(-5.)).h(px(10.)),
            ),
        };
        line.children(is_lit.then_some(light)).child(handle)
    }
}

const fn cursor(axis: Axis) -> CursorStyle {
    match axis {
        Axis::Horizontal => CursorStyle::ResizeColumn,
        Axis::Vertical => CursorStyle::ResizeRow,
    }
}

impl Default for PanesView {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for PanesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = self.root.as_ref().map(|root| self.draw_node(root, cx));
        // Keeps the cursor, and what is in the panes from following the mouse.
        let cover = self.drag.as_ref().map(|drag| {
            let cover = div().absolute().top_0().left_0().size_full();
            cover.occlude().cursor(cursor(drag.axis))
        });
        div()
            .relative()
            .size_full()
            .child(Self::follow_pointer(cx))
            .children(root)
            .children(cover)
    }
}
