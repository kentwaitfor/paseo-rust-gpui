//! Lists whose items people drag to another place.
//!
//! With a mouse an item follows as soon as the mouse moves. A finger has to rest on it first, as it
//! would scroll otherwise.

mod movement;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, EventEmitter, HitboxBehavior, LongPressEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent,
    ScrollHandle, ScrollSource, Subscription, Task, TouchDragEvent, TouchPhase, Window, canvas,
    div, point, px,
};

use self::movement::{Movement, Span};
use crate::{scroller, shell};

/// The mouse has to move further than this.
const STARTS: f64 = 6.;
/// How long a finger has to rest.
const HOLD: Duration = Duration::from_millis(180);

/// The user put an item of a list to the place of another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reorder<L> {
    /// Nothing should change in the list until it is over.
    Started,
    Dropped {
        list: L,
        from: usize,
        to: usize,
    },
    /// It is where it was before.
    Cancelled,
}

type Spans<L> = Rc<RefCell<BTreeMap<(L, usize), Bounds<Pixels>>>>;

/// Some lists that scroll together, by their names `L`. Only one item moves at a time.
pub struct Reordering<L> {
    scroll: ScrollHandle,
    clock: Box<dyn Fn(&App) -> Duration>,
    /// Where the items were drawn last, without what moved them.
    drawn: Spans<L>,
    /// The end of what scrolls, as it was drawn last.
    end: Rc<Cell<Pixels>>,
    grab: Option<Grab<L>>,
    /// The press that ends a drag does nothing else.
    has_dragged: bool,
}

struct Grab<L> {
    list: L,
    item: usize,
    count: usize,
    at: Point<Pixels>,
    how: How,
}

enum How {
    /// The mouse went down.
    Pressed,
    /// A finger did.
    Resting { _rested: Task<()> },
    Moving {
        movement: Movement,
        pointer: Point<Pixels>,
        /// How far the list was scrolled.
        scroll: Pixels,
        by_finger: bool,
        seen: Duration,
        _escape: Subscription,
    },
}

impl<L: 'static> EventEmitter<Reorder<L>> for Reordering<L> {}

impl<L: Clone + Ord + 'static> Reordering<L> {
    pub fn new(scroll: ScrollHandle, cx: &App) -> Self {
        let start = cx.background_executor().now();
        Self {
            scroll,
            clock: Box::new(move |cx| cx.background_executor().now() - start),
            drawn: Spans::default(),
            end: Rc::default(),
            grab: None,
            has_dragged: false,
        }
    }

    fn moving(&self) -> Option<(&Grab<L>, &Movement)> {
        let grab = self.grab.as_ref()?;
        match &grab.how {
            How::Moving { movement, .. } => Some((grab, movement)),
            How::Pressed | How::Resting { .. } => None,
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.moving().is_some()
    }

    /// Whether the user drags this one.
    pub fn is_dragged(&self, list: &L, item: usize) -> bool {
        self.moving()
            .is_some_and(|(grab, _)| grab.list == *list && grab.item == item)
    }

    /// Whether the press that somebody just heard was the end of a drag.
    pub fn takes_press(&self) -> bool {
        self.has_dragged || self.is_dragging()
    }

    /// Where an item was drawn last.
    pub fn place_of(&self, list: L, item: usize) -> Option<Bounds<Pixels>> {
        self.drawn.borrow().get(&(list, item)).copied()
    }

    /// Leaves everything as it was.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        let was_dragging = self.is_dragging();
        self.grab = None;
        if was_dragging {
            cx.emit(Reorder::Cancelled);
            cx.notify();
        }
    }

    fn press(&mut self, grab: (L, usize, usize), at: Point<Pixels>) {
        if !self.takes_press() {
            let (list, item, count) = grab;
            self.grab = Some(Grab {
                list,
                item,
                count,
                at,
                how: How::Pressed,
            });
        }
    }

    fn rest(&mut self, grab: (L, usize, usize), at: Point<Pixels>, cx: &mut Context<Self>) {
        self.cancel(cx);
        self.press(grab, at);
        let wait = cx.background_executor().timer(HOLD);
        let rested = cx.spawn(async move |own, cx| {
            wait.await;
            // The list may be gone.
            let _ = own.update(cx, |own, cx| own.start(at, true, cx));
        });
        if let Some(grab) = &mut self.grab {
            grab.how = How::Resting { _rested: rested };
        }
    }

    fn start(&mut self, pointer: Point<Pixels>, by_finger: bool, cx: &mut Context<Self>) {
        let now = (self.clock)(cx);
        let Some(grab) = &mut self.grab else {
            return;
        };
        let scroll = self.scroll.offset().y;
        let drawn = self.drawn.borrow();
        let spans = (0..grab.count).map(|item| {
            let own = drawn.get(&(grab.list.clone(), item))?;
            Some(Span {
                top: (own.top() - scroll).into(),
                height: own.size.height.into(),
            })
        });
        let Some(spans) = spans.collect() else {
            drop(drawn);
            self.grab = None;
            return;
        };
        drop(drawn);
        let own = cx.weak_entity();
        grab.how = How::Moving {
            movement: Movement::new(spans, grab.item, now),
            pointer,
            scroll,
            by_finger,
            seen: now,
            _escape: cx.intercept_keystrokes(move |event, _, cx| {
                if event.keystroke.key == "escape" {
                    let _ = own.update(cx, |own, cx| own.cancel(cx));
                }
            }),
        };
        cx.emit(Reorder::Started);
        cx.notify();
    }

    fn follow_mouse(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(grab) = &self.grab else {
            return;
        };
        match &grab.how {
            How::Pressed if !event.dragging() => self.grab = None,
            How::Pressed if (event.position - grab.at).magnitude() > STARTS => {
                self.start(event.position, false, cx);
            }
            How::Moving { by_finger, .. } if !by_finger => self.pull(event.position, cx),
            _ => {}
        }
    }

    fn pull(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(grab) = &mut self.grab
            && let How::Moving {
                movement, pointer, ..
            } = &mut grab.how
        {
            *pointer = to;
            movement.pull((to.y - grab.at.y).into());
            cx.notify();
        }
    }

    /// Its last press is still to come to those who listen.
    fn drop_it(&mut self, cx: &mut Context<Self>) {
        let Some((grab, movement)) = self.moving() else {
            self.grab = None;
            return;
        };
        let (list, from, to) = (grab.list.clone(), movement.held(), movement.over());
        self.grab = None;
        self.has_dragged = true;
        cx.emit(match from == to {
            true => Reorder::Cancelled,
            false => Reorder::Dropped { list, from, to },
        });
        cx.notify();
        let own = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = own.update(cx, |own, _| own.has_dragged = false);
        });
    }

    fn is_held_by_finger(&self) -> bool {
        let how = self.grab.as_ref().map(|grab| &grab.how);
        matches!(how, Some(How::Moving { by_finger, .. }) if *by_finger)
    }

    /// A finger that moves would scroll. Whether it drags instead.
    fn hear_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.source != ScrollSource::Touch {
            return false;
        }
        if !self.is_held_by_finger() {
            let how = self.grab.as_ref().map(|grab| &grab.how);
            if matches!(how, Some(How::Resting { .. })) {
                self.grab = None;
            }
            return false;
        }
        // Nothing else follows this finger any more.
        scroller::keep_all(cx);
        if let Some(How::Moving { pointer, .. }) = self.grab.as_ref().map(|grab| &grab.how) {
            let to = *pointer + event.delta.pixel_delta(px(1.));
            match event.touch_phase {
                TouchPhase::Started | TouchPhase::Moved => self.pull(to, cx),
                TouchPhase::Ended => self.drop_it(cx),
                TouchPhase::Cancelled => self.cancel(cx),
            }
        }
        if !self.is_dragging() {
            window.defer(cx, shell::end_momentum);
        }
        true
    }

    /// GPUI tells of a finger in this way if it rested for longer.
    fn hear_rest(&mut self, event: &LongPressEvent, cx: &mut Context<Self>) -> bool {
        if !self.is_held_by_finger() {
            return false;
        }
        match event.phase {
            TouchPhase::Started => {}
            TouchPhase::Moved => self.pull(event.position, cx),
            TouchPhase::Ended => self.drop_it(cx),
            TouchPhase::Cancelled => self.cancel(cx),
        }
        true
    }

    /// The items of a list, below each other. The dragged one is over the rest.
    pub fn items(&self, list: &L, items: Vec<AnyElement>) -> Div {
        let movement = self.moving().filter(|(grab, _)| grab.list == *list);
        let movement = movement.map(|(_, movement)| movement);
        self.forget(list, items.len()..usize::MAX);
        let mut held = None;
        let mut all = Vec::new();
        for (item, content) in items.into_iter().enumerate() {
            let shift = movement.map_or(0., |movement| movement.shift(item));
            let measured = div()
                .relative()
                .flex_none()
                .flex()
                .flex_col()
                .child(self.measure((list.clone(), item), px(shift)))
                .child(content);
            match movement {
                Some(movement) if movement.held() == item => {
                    all.push(div().flex_none().h(px(movement.room().height)));
                    let place = div().absolute().left_0().right_0();
                    let place = place.top(px(movement.place_of_held()));
                    // What is below it does not feel the mouse.
                    let place = place.block_mouse_except_scroll();
                    held = Some(place.child(measured));
                }
                Some(_) => all.push(measured.top(px(shift))),
                None => all.push(measured),
            }
        }
        let list = div().relative().flex_none().flex().flex_col();
        list.children(all).children(held)
    }

    /// The end of everything that scrolls. It gives way to an item that is dragged past it, so
    /// that the list scrolls on for as long as the user holds it there, as in the original.
    pub fn end(&self) -> impl IntoElement + use<L> {
        let beyond = self.moving().and_then(|(grab, _)| {
            let held = self.place_of(grab.list.clone(), grab.item)?;
            Some((held.bottom() - self.end.get()).max(px(0.)))
        });
        let end = self.end.clone();
        let measured = canvas(move |bounds, _, _| end.set(bounds.top()), |_, (), _, _| {});
        div()
            .relative()
            .flex_none()
            .h(beyond.unwrap_or_default())
            .child(measured.absolute().size_full())
    }

    fn forget(&self, list: &L, items: Range<usize>) {
        let mut drawn = self.drawn.borrow_mut();
        drawn.retain(|(own, item), _| own != list || !items.contains(item));
    }

    fn measure(&self, item: (L, usize), shift: Pixels) -> impl IntoElement + use<L> {
        let drawn = self.drawn.clone();
        canvas(
            move |bounds, _, _| {
                let own = Bounds::new(bounds.origin - point(px(0.), shift), bounds.size);
                drawn.borrow_mut().insert(item, own);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// Lets time pass, before what scrolls is drawn.
    pub fn advance(&mut self, window: &Window, cx: &Context<Self>) {
        let now = (self.clock)(cx);
        let Some(grab) = &mut self.grab else {
            return;
        };
        let How::Moving {
            movement,
            pointer,
            scroll,
            seen,
            ..
        } = &mut grab.how
        else {
            return;
        };
        let drawn = self.drawn.borrow();
        let held = drawn.get(&(grab.list.clone(), grab.item));
        let mut has_more = held.is_some_and(|held| movement.measure_held(held.size.height.into()));
        let (view, before) = (self.scroll.bounds(), self.scroll.offset());
        let at = pointer.y - view.top();
        let by = movement.scroll(at.into(), view.size.height.into(), now - *seen);
        *seen = now;
        let most = self.scroll.max_offset().y;
        let after = (before.y - px(by)).clamp(-most.max(px(0.)), px(0.));
        if after != before.y {
            self.scroll.set_offset(point(before.x, after));
        }
        movement.scrolled((*scroll - after).into());
        has_more |= movement.advance(now) || after != before.y;
        // At rest near an end, it goes on as soon as there is something to scroll.
        has_more |= movement.scroll(at.into(), view.size.height.into(), HOLD) != 0.;
        if has_more {
            let own = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                let _ = own.update(cx, |_, cx| cx.notify());
            });
        }
    }
}

/// Where the user can take hold of an item, which is one of `count` in its list.
pub fn handle<L: Clone + Ord + 'static>(
    own: &Entity<Reordering<L>>,
    (list, item, count): (L, usize, usize),
    content: impl IntoElement,
) -> Div {
    let (own, grab) = (own.clone(), (list, item, count));
    let (pressed, by_mouse) = (own.clone(), grab.clone());
    let area = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                let starts = event.phase == TouchPhase::Started;
                if phase.bubble() && starts && hitbox.is_hovered(window) {
                    let at = event.position;
                    own.update(cx, |own, cx| own.rest(grab.clone(), at, cx));
                }
            });
        },
    );
    div()
        .relative()
        .child(area.absolute().size_full())
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            pressed.update(cx, |own, _| own.press(by_mouse.clone(), event.position));
        })
        .child(content)
}

/// Follows the pointer wherever it goes. It has to come before the lists.
pub fn follow<L: Clone + Ord + 'static>(own: &Entity<Reordering<L>>) -> impl IntoElement + use<L> {
    let own = own.clone();
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let moved = own.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() && moved.read(cx).grab.is_some() {
                    moved.update(cx, |own, cx| own.follow_mouse(event, cx));
                }
            });
            let (tapped, released) = (own.clone(), own.clone());
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                // What GPUI makes of a finger that did not move.
                if phase.capture() && tapped.read(cx).is_held_by_finger() {
                    tapped.update(cx, |own, cx| own.drop_it(cx));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && released.read(cx).grab.is_some() {
                    released.update(cx, |own, cx| own.drop_it(cx));
                }
            });
            let (scrolled, rested) = (own.clone(), own);
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase.capture()
                    && scrolled.update(cx, |own, cx| own.hear_scroll(event, window, cx))
                {
                    cx.stop_propagation();
                }
            });
            window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                if phase.capture() && rested.update(cx, |own, cx| own.hear_rest(event, cx)) {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_0()
}
