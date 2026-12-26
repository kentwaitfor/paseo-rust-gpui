//! Rows that a mouse, or the keyboard at a [`grip_button`], brings into another order.
//!
//! ```ignore
//! let rows = reorder.update(cx, |reorder, _| reorder.order(&ids));
//! let rows = rows.into_iter().map(|at| (ids[at].clone(), draw(at)));
//! reorderable(&reorder, rows, window, cx)
//! ```
//!
//! As in the original, the mouse takes a row anywhere once it has moved a little. The others make
//! room, and the dropped order stays until the owner has it too, or another one. What
//! [`scrolled`](crate::scrolled::scrolled) says to be around the rows scrolls along with a row that
//! goes to its edge.

use std::collections::HashMap;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, EventEmitter, KeyDownEvent, KeystrokeEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Role, ScrollHandle,
    SharedString, Stateful, Subscription, Window, canvas, deferred, div, point, px, relative,
};
use web_time::Instant;

use crate::control::{Control, Ring};
use crate::curve::{ease, ease_in_out};
use crate::names::{Name, Named};
use crate::scrolled::around;

/// The mouse moves so far before it takes a row.
const REACH: f32 = 6.;
const SLIDE: Duration = Duration::from_millis(250);
/// Of the row that is taken.
const OPACITY: f32 = 0.9;
/// How much wider that row is, at each side. The original draws all of it 2% larger.
const WIDER: f32 = 0.01;
/// The part of what scrolls, at both ends, where it scrolls along with the mouse.
const EDGE: f32 = 0.2;
/// How far it scrolls at its very end, and how often.
const FASTEST: f32 = 10.;
const TICK: Duration = Duration::from_millis(5);

/// The user dropped a row. All IDs in the new order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reordered(pub Vec<String>);

/// From the top of a row to its bottom.
type Span = (f32, f32);

enum By {
    Mouse {
        from: gpui::Point<Pixels>,
        now: gpui::Point<Pixels>,
        is_moving: bool,
        /// Whether it went up and down since. Nothing scrolls the other way.
        went: [bool; 2],
        /// When it scrolled last, while it rests near an end.
        scrolled: Option<Instant>,
    },
    Keys {
        /// Without what was scrolled since.
        distance: f32,
        _keys: Subscription,
    },
}

struct Held {
    id: String,
    /// Where it was and where the others were when it was taken.
    at: usize,
    ids: Vec<String>,
    spans: Vec<Span>,
    /// How far it was scrolled then, and how far since.
    scroll: f32,
    scrolled: f32,
    by: By,
}

impl Held {
    const fn is_by_mouse(&self) -> bool {
        matches!(self.by, By::Mouse { .. })
    }

    const fn is_moving(&self) -> bool {
        match self.by {
            By::Mouse { is_moving, .. } => is_moving,
            By::Keys { .. } => true,
        }
    }

    /// How far it is from its place among the others.
    fn distance(&self) -> f32 {
        if !self.is_moving() {
            return 0.;
        }
        let own = match &self.by {
            By::Mouse { from, now, .. } => f32::from(now.y - from.y),
            By::Keys { distance, .. } => *distance,
        };
        own + self.scrolled
    }

    /// Whose place it would take.
    fn over(&self) -> usize {
        nearest(&self.spans, self.at, self.distance())
    }
}

/// A row on its way to where it makes room.
#[derive(Clone, Copy)]
struct Slide {
    from: f32,
    to: f32,
    since: Instant,
}

impl Slide {
    fn at(self, now: Instant) -> f32 {
        let part = now.duration_since(self.since).as_secs_f32() / SLIDE.as_secs_f32();
        self.from + (self.to - self.from) * ease(part.min(1.))
    }
}

/// What scrolls, on its way to where an arrow brings the row, as browsers do it smoothly.
#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    since: Instant,
}

impl Glide {
    /// Where it is, and whether it goes on.
    fn at(self, now: Instant) -> (f32, bool) {
        let way = self.to - self.from;
        let time = way.abs().sqrt() / 60.;
        let part = now.duration_since(self.since).as_secs_f32() / time.max(f32::EPSILON);
        (self.from + way * ease_in_out(part.min(1.)), part < 1.)
    }
}

/// How far something scrolls in one tick when the mouse is at `at`, between its ends.
fn pull(at: f32, (top, bottom): Span) -> f32 {
    let edge = (bottom - top) * EDGE;
    if edge <= 0. {
        0.
    } else if at <= top + edge {
        -FASTEST * (top + edge - at) / edge
    } else if at >= bottom - edge {
        FASTEST * (at - bottom + edge) / edge
    } else {
        0.
    }
}

/// How far it scrolls when an arrow brings the top of a row by `way` to `to`. `area` is what
/// scrolls, and `room` how far it can go up and down.
fn scrolls_by(to: f32, way: f32, is_down: bool, (top, bottom): Span, [up, down]: [f32; 2]) -> f32 {
    let middle = f32::midpoint(top, bottom);
    if is_down && !(top..=middle).contains(&to) {
        way.min(down)
    } else if !is_down && !(middle..=bottom).contains(&to) {
        way.max(-up)
    } else {
        0.
    }
}

struct Dropped {
    order: Vec<String>,
    /// What the owner had then.
    replaces: Vec<String>,
}

#[derive(Default)]
pub struct Reorder {
    spans: HashMap<String, Span>,
    held: Option<Held>,
    slides: HashMap<String, Slide>,
    dropped: Option<Dropped>,
    ends_drag: bool,
    /// What scrolls the rows, if anything does.
    around: Option<ScrollHandle>,
    glide: Option<Glide>,
}

impl EventEmitter<Reordered> for Reorder {}

/// The row whose middle is nearest to that of the row `at` after it moved by `distance`.
fn nearest(spans: &[Span], at: usize, distance: f32) -> usize {
    let middle = |(top, bottom): Span| f32::midpoint(top, bottom);
    let Some(own) = spans.get(at).copied().map(middle) else {
        return at;
    };
    let far = |span: &Span| (middle(*span) - own - distance).abs();
    let all = spans.iter().enumerate();
    let nearest = all.min_by(|(_, one), (_, other)| far(one).total_cmp(&far(other)));
    nearest.map_or(at, |(nearest, _)| nearest)
}

/// How far row `at` is from its place after an arrow brought it to the next one, as `dnd-kit` does it.
fn step(spans: &[Span], at: usize, distance: f32, is_down: bool) -> Option<f32> {
    let (top, bottom) = *spans.get(at)?;
    let (now, end) = (top + distance, bottom + distance);
    let is_ahead = |span: &Span| if is_down { span.0 > now } else { span.0 < now };
    let far = |span: &Span| (span.0 - now).abs() + (span.1 - end).abs();
    let all = spans.iter().enumerate();
    let mut ahead: Vec<_> = all.filter(|(_, span)| is_ahead(span)).collect();
    ahead.sort_by(|(_, one), (_, other)| far(one).total_cmp(&far(other)));
    let over = nearest(spans, at, distance);
    let (next, span) = match ahead[..] {
        [(first, _), second, ..] if first == over => second,
        [first, ..] => first,
        [] => return None,
    };
    // Below its own place, it ends where the other one does.
    Some(if next > at {
        span.1 - bottom
    } else {
        span.0 - top
    })
}

/// How far row `index` goes to make room when row `at`, which is so high, would take the place of
/// row `over`.
fn room(index: usize, at: usize, over: usize, height: f32) -> f32 {
    if at < index && index <= over {
        -height
    } else if over <= index && index < at {
        height
    } else {
        0.
    }
}

impl Reorder {
    /// In which order to draw the rows with these IDs, as their numbers.
    pub fn order(&mut self, ids: &[String]) -> Vec<usize> {
        let own = || (0..ids.len()).collect();
        let Some(dropped) = &self.dropped else {
            return own();
        };
        if dropped.replaces != ids {
            // The owner has another order since.
            self.dropped = None;
            return own();
        }
        let place = |id| ids.iter().position(|own| own == id);
        dropped.order.iter().filter_map(place).collect()
    }

    pub fn is_dragged(&self, id: &str) -> bool {
        let held = self.held.as_ref();
        held.is_some_and(|held| held.is_moving() && held.id == id)
    }

    /// Whether a click is only the end of a drag.
    pub fn ends_drag(&self) -> bool {
        self.ends_drag
    }

    fn is_held_by_keys(&self) -> bool {
        self.held.as_ref().is_some_and(|held| !held.is_by_mouse())
    }

    fn hold(&mut self, id: &str, ids: &[String], by: By) {
        let at = ids.iter().position(|own| own == id);
        let spans = ids.iter().map(|id| self.spans.get(id).copied());
        self.held = at.zip(spans.collect()).map(|(at, spans)| Held {
            id: id.into(),
            at,
            ids: ids.into(),
            spans,
            scroll: self.scroll(),
            scrolled: 0.,
            by,
        });
    }

    /// How far the rows are scrolled.
    fn scroll(&self) -> f32 {
        let around = self.around.as_ref();
        around.map_or(0., |around| -f32::from(around.offset().y))
    }

    /// How far they can go up and down.
    fn room(&self) -> [f32; 2] {
        let (now, around) = (self.scroll(), self.around.as_ref());
        let most = around.map_or(0., |around| around.max_offset().y.into());
        [now.max(0.), (most - now).max(0.)]
    }

    fn scroll_to(&self, to: f32) {
        if let Some(around) = &self.around {
            let [up, down] = self.room();
            let now = self.scroll();
            let to = to.clamp(now - up, now + down);
            around.set_offset(point(around.offset().x, px(-to)));
        }
    }

    /// Scrolls on, before the rows are drawn. Whether it needs another frame for that.
    fn scroll_on(&mut self, now: Instant) -> bool {
        let mut goes_on = false;
        if let Some(glide) = self.glide {
            let (to, is_on_way) = glide.at(now);
            self.scroll_to(to);
            if !is_on_way {
                self.glide = None;
            }
            goes_on = is_on_way;
        }
        if let Some(by) = self.pulled(now) {
            let before = self.scroll();
            self.scroll_to(before + by);
            goes_on = true;
        }
        let scroll = self.scroll();
        if let Some(held) = &mut self.held {
            held.scrolled = scroll - held.scroll;
        }
        goes_on
    }

    /// How far the mouse scrolled since the last time, if it is near an end.
    fn pulled(&mut self, now: Instant) -> Option<f32> {
        let [up, down] = self.room();
        let area = self.around.as_ref()?.bounds();
        let Some(By::Mouse {
            now: place,
            is_moving: true,
            went,
            scrolled,
            ..
        }) = self.held.as_mut().map(|held| &mut held.by)
        else {
            return None;
        };
        let by = pull(place.y.into(), (area.top().into(), area.bottom().into()));
        let can = if by < 0. {
            went[0] && up > 0.
        } else {
            by > 0. && went[1] && down > 0.
        };
        if !can {
            *scrolled = None;
            return None;
        }
        let before = scrolled.replace(now).unwrap_or(now);
        Some(by * now.duration_since(before).as_secs_f32() / TICK.as_secs_f32())
    }

    fn press(&mut self, id: &str, ids: &[String], place: gpui::Point<Pixels>) {
        if !self.is_held_by_keys() {
            let by = By::Mouse {
                from: place,
                now: place,
                is_moving: false,
                went: [false; 2],
                scrolled: None,
            };
            self.hold(id, ids, by);
        }
    }

    fn drag(&mut self, to: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        let held = self.held.as_mut().map(|held| &mut held.by);
        let Some(By::Mouse {
            from,
            now,
            is_moving,
            went,
            ..
        }) = held
        else {
            return;
        };
        let way = to - *from;
        if *is_moving {
            went[0] |= to.y < now.y;
            went[1] |= to.y > now.y;
        } else if f32::from(way.x).hypot(way.y.into()) > REACH {
            *is_moving = true;
        }
        *now = to;
        if *is_moving {
            cx.notify();
        }
    }

    /// The keyboard takes a row.
    fn lift(&mut self, id: &str, ids: &[String], window: &Window, cx: &mut Context<Self>) {
        if self.held.is_some() {
            return;
        }
        let (own, here) = (cx.weak_entity(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == here {
                // The rows may be gone.
                let _ = own.update(cx, |own, cx| own.hear_key(event, cx));
            }
        });
        let by = By::Keys {
            distance: 0.,
            _keys: keys,
        };
        self.hold(id, ids, by);
        cx.notify();
    }

    fn hear_key(&mut self, event: &KeystrokeEvent, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => self.step(false, cx),
            "down" => self.step(true, cx),
            // They do nothing, but nothing else gets them.
            "left" | "right" => {}
            "space" | "enter" | "tab" => self.drop_row(cx),
            // As in the original, it also closes the dialog that the rows are in.
            "escape" => return self.cancel(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn step(&mut self, is_down: bool, cx: &mut Context<Self>) {
        let room = self.room();
        let Some(held) = &mut self.held else {
            return;
        };
        let before = held.distance();
        let By::Keys { distance, .. } = &mut held.by else {
            return;
        };
        let Some(far) = step(&held.spans, held.at, before, is_down) else {
            return;
        };
        let way = far - before;
        // In the window, where it was scrolled away from.
        let to = held.spans[held.at].0 + *distance + way;
        let area = self.around.as_ref().map(ScrollHandle::bounds);
        let by = area.map_or(0., |area| {
            let area = (area.top().into(), area.bottom().into());
            scrolls_by(to, way, is_down, area, room)
        });
        *distance += way - by;
        if by != 0. {
            let from = self.scroll();
            self.glide = Some(Glide {
                from,
                to: from + by,
                since: cx.background_executor().now(),
            });
        }
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.held = None;
        self.slides.clear();
        cx.notify();
    }

    fn drop_row(&mut self, cx: &mut Context<Self>) {
        let Some(held) = self.held.take() else {
            return;
        };
        self.slides.clear();
        if !held.is_moving() {
            return;
        }
        self.ends_drag = true;
        let own = cx.entity();
        cx.defer(move |cx| own.update(cx, |own, _| own.ends_drag = false));
        let over = held.over();
        if over != held.at {
            let mut order = held.ids.clone();
            let id = order.remove(held.at);
            order.insert(over, id);
            // What the owner has may be another order than the one to see.
            let replaces = match self.dropped.take() {
                Some(before) => before.replaces,
                None => held.ids,
            };
            self.dropped = Some(Dropped {
                order: order.clone(),
                replaces,
            });
            cx.emit(Reordered(order));
        }
        cx.notify();
    }

    /// How far down the row is from its place, and whether it still moves by itself.
    fn shift(&mut self, id: &str, now: Instant) -> (f32, bool) {
        let Some(held) = self.held.as_ref().filter(|held| held.is_moving()) else {
            return (0., false);
        };
        if held.id == id {
            return (held.distance(), false);
        }
        let Some(index) = held.ids.iter().position(|own| own == id) else {
            return (0., false);
        };
        let (top, bottom) = held.spans[held.at];
        let to = room(index, held.at, held.over(), bottom - top);
        let slide = self.slides.get(id).copied();
        let slide = match slide {
            Some(slide) if slide.to == to => slide,
            None if to == 0. => return (0., false),
            before => Slide {
                from: before.map_or(0., |before| before.at(now)),
                to,
                since: now,
            },
        };
        self.slides.insert(id.into(), slide);
        (slide.at(now), now < slide.since + SLIDE)
    }
}

/// Draws the rows with their IDs and what screen readers call them, one below the other. The mouse
/// takes them anywhere, and the keyboard while it is on the row itself.
pub fn reorderable(
    state: &Entity<Reorder>,
    rows: impl IntoIterator<Item = (String, SharedString, AnyElement)>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let rows: Vec<_> = rows.into_iter().collect();
    let ids: Vec<_> = rows.iter().map(|(id, ..)| id.clone()).collect();
    let rows = rows.into_iter().map(|(id, label, content)| {
        let name = row_name(&id);
        let row = div().named(name.clone()).role(Role::Button);
        let row = row.aria_label(label).cursor_default();
        let row = grip_button(state, &id, &ids, name, row).child(content);
        (id, row.into_any_element())
    });
    let rows: Vec<_> = rows.collect();
    reorderable_by_grip(state, rows, window, cx)
}

/// The row with this ID, where the keyboard can take it.
pub fn row_name(id: &str) -> Name {
    Name::of(id, "sortable")
}

/// Lets the mouse take the row with this `id`, one of `ids`, at `handle`.
pub fn grip<E: InteractiveElement>(
    state: &Entity<Reorder>,
    id: &str,
    ids: &[String],
    handle: E,
) -> E {
    let (state, id, ids) = (state.clone(), id.to_owned(), ids.to_vec());
    handle.on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
        state.update(cx, |state, _| state.press(&id, &ids, event.position));
    })
}

/// Like [`grip`], for a button at which the keyboard can take the row, too.
pub fn grip_button(
    state: &Entity<Reorder>,
    id: &str,
    ids: &[String],
    name: Name,
    handle: Stateful<Div>,
) -> Control {
    let (own, row, all) = (state.clone(), id.to_owned(), ids.to_vec());
    let button = Control::new(name, grip(state, id, ids, handle), Ring::Around(px(0.)));
    button.on_click(Box::new(move |event, window, cx| {
        if event.is_keyboard() {
            own.update(cx, |state, cx| state.lift(&row, &all, window, cx));
        }
    }))
}

/// Like [`reorderable`], where only what is a [`grip`] takes a row.
pub fn reorderable_by_grip(
    state: &Entity<Reorder>,
    rows: impl IntoIterator<Item = (String, AnyElement)>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let now = cx.background_executor().now();
    let mut goes_on = state.update(cx, |state, _| state.scroll_on(now));
    let drawn: Vec<_> = rows
        .into_iter()
        .map(|(id, content)| {
            let (shift, slides) = state.update(cx, |state, _| state.shift(&id, now));
            goes_on |= slides;
            let is_dragged = state.read(cx).is_dragged(&id);
            let row = div()
                .relative()
                .top(px(shift))
                .child(measure(state.clone(), id))
                .child(content);
            if is_dragged {
                // Over the others, also over those below it.
                let row = row.mx(relative(-WIDER)).opacity(OPACITY);
                div().child(deferred(row)).into_any_element()
            } else {
                row.into_any_element()
            }
        })
        .collect();
    if goes_on {
        window.request_animation_frame();
    }
    div().relative().children(drawn).child(follow(state))
}

/// Learns where a row is while nothing moves.
fn measure(state: Entity<Reorder>, id: String) -> impl IntoElement {
    canvas(
        move |bounds: Bounds<Pixels>, _, cx| {
            state.update(cx, |state, _| {
                if state.held.is_none() {
                    let span = (bounds.top().into(), bounds.bottom().into());
                    state.spans.insert(id, span);
                }
            });
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

/// Follows the mouse wherever it goes while it has a row.
fn follow(state: &Entity<Reorder>) -> impl IntoElement + use<> {
    let (state, scrolled) = (state.clone(), state.clone());
    canvas(
        move |_, _, cx| scrolled.update(cx, |state, _| state.around = around()),
        move |_, (), window, _| {
            let (moved, released, cancelled) = (state.clone(), state.clone(), state.clone());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() && moved.read(cx).held.as_ref().is_some_and(Held::is_by_mouse) {
                    moved.update(cx, |state, cx| {
                        if event.dragging() {
                            state.drag(event.position, cx);
                        } else {
                            // It was released where nobody could hear it.
                            state.cancel(cx);
                        }
                    });
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                let held = released.read(cx).held.as_ref();
                if phase.capture() && held.is_some_and(Held::is_by_mouse) {
                    released.update(cx, Reorder::drop_row);
                }
            });
            window.on_key_event(move |event: &KeyDownEvent, phase, _, cx| {
                let is_moving = |held: &Held| held.is_by_mouse() && held.is_moving();
                if phase.capture()
                    && event.keystroke.key == "escape"
                    && cancelled.read(cx).held.as_ref().is_some_and(is_moving)
                {
                    cx.stop_propagation();
                    cancelled.update(cx, Reorder::cancel);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPANS: [Span; 4] = [(0., 50.), (50., 130.), (130., 180.), (180., 230.)];

    #[test]
    fn a_row_takes_the_place_with_the_nearest_middle() {
        assert_eq!(nearest(&SPANS, 0, 0.), 0);
        assert_eq!(nearest(&SPANS, 0, 30.), 0);
        assert_eq!(nearest(&SPANS, 0, 40.), 1);
        assert_eq!(nearest(&SPANS, 0, 1000.), 3);
        assert_eq!(nearest(&SPANS, 3, -120.), 1);
        assert_eq!(nearest(&SPANS, 9, 10.), 9);
    }

    #[test]
    fn an_arrow_brings_a_row_to_the_next_place() {
        let down = |at, distance| step(&SPANS, at, distance, true);
        let up = |at, distance| step(&SPANS, at, distance, false);
        assert_eq!(down(0, 0.), Some(80.));
        assert_eq!(down(0, 80.), Some(130.));
        assert_eq!(down(0, 130.), Some(180.));
        assert_eq!(down(0, 180.), None);
        assert_eq!(up(0, 80.), Some(0.));
        assert_eq!(up(3, 0.), Some(-50.));
        assert_eq!(up(3, -50.), Some(-130.));
        assert_eq!(up(0, 0.), None);
    }

    #[test]
    fn a_page_scrolls_faster_towards_its_ends() {
        let area = (100., 600.);
        for (at, by) in [(100., -10.), (150., -5.), (200., 0.), (400., 0.)] {
            assert_eq!(pull(at, area), by, "{at}");
        }
        for (at, by) in [(500., 0.), (550., 5.), (600., 10.), (650., 15.)] {
            assert_eq!(pull(at, area), by, "{at}");
        }
        assert_eq!(pull(0., (0., 0.)), 0.);
    }

    #[test]
    fn a_page_scrolls_when_an_arrow_goes_beyond_its_middle() {
        let by = |to, way, is_down, room| scrolls_by(to, way, is_down, (0., 400.), room);
        assert_eq!(by(150., 80., true, [0., 500.]), 0.);
        assert_eq!(by(250., 80., true, [0., 500.]), 80.);
        // What it can't scroll, the row goes by itself.
        assert_eq!(by(250., 80., true, [0., 30.]), 30.);
        assert_eq!(by(250., -80., false, [500., 0.]), 0.);
        assert_eq!(by(150., -80., false, [500., 0.]), -80.);
        assert_eq!(by(150., -80., false, [30., 0.]), -30.);
        assert_eq!(by(150., -80., false, [0., 0.]), 0.);
    }

    #[test]
    fn the_rows_between_make_room() {
        let down: Vec<_> = (0..4).map(|index| room(index, 0, 2, 50.)).collect();
        assert_eq!(down, [0., -50., -50., 0.]);
        let up: Vec<_> = (0..4).map(|index| room(index, 3, 1, 50.)).collect();
        assert_eq!(up, [0., 50., 50., 0.]);
    }

    #[test]
    fn the_dropped_order_stays_until_the_owner_has_another_one() {
        let ids = |ids: &str| ids.chars().map(String::from).collect::<Vec<_>>();
        let mut own = Reorder {
            dropped: Some(Dropped {
                order: ids("bca"),
                replaces: ids("abc"),
            }),
            ..Reorder::default()
        };
        assert_eq!(own.order(&ids("abc")), [1, 2, 0]);
        assert_eq!(own.order(&ids("bca")), [0, 1, 2]);
        assert_eq!(own.order(&ids("abc")), [0, 1, 2]);
    }
}
