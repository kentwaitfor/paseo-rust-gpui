//! A thick track with a few places to stop. A press goes to the place that is pressed, and a drag
//! sideways goes along them until it is let go.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Div, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Role, ScrollEvent, ScrollSource, SharedString, Stateful, TouchPhase, Window, canvas,
    div, px, relative,
};

use crate::card::line;
use crate::color::Color;
use crate::control::{Control, PALE, Ring};
use crate::names::{Name, Named};
use crate::shell::end_momentum;
use crate::switch::below_thumb;
use crate::theme::{ActiveTheme, Theme, radius};

/// What can be pressed is a bit higher than the track.
const BAND: f32 = 36.;
const TRACK: f32 = 28.;
const THUMB: f32 = 24.;
const DOT: f32 = 6.;
/// The first and the last place are this far from the ends of the track.
const EDGE: f32 = TRACK / 2.;
/// How far a mouse or a finger goes sideways before the thumb follows it.
const FOLLOW_AFTER: f32 = 6.;
/// How far it may go up or down before then.
const GIVE_UP_AFTER: f32 = 12.;

/// Does something with the place that a person took.
pub type Take = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// One of the places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub name: Name,
    pub label: SharedString,
}

/// Where the middle of a place is, from 0 to 1.
fn fraction(at: usize, count: usize) -> f32 {
    if count <= 1 {
        return 0.;
    }
    // There are only a few.
    #[allow(clippy::cast_precision_loss)]
    let fraction = at.min(count - 1) as f32 / (count - 1) as f32;
    fraction
}

/// The place that is nearest to a point on the way from the first to the last.
fn nearest(x: f32, width: f32, count: usize) -> usize {
    if count <= 1 || width <= 0. {
        return 0;
    }
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let nearest = ((x / width).clamp(0., 1.) * (count - 1) as f32).round() as usize;
    nearest
}

/// What a mouse button or a finger does since it went down.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    Free,
    /// It may still be a press, or a movement of what is around the slider.
    Undecided {
        from: Point<Pixels>,
    },
    Following {
        at: usize,
    },
}

struct State {
    hold: Hold,
    band: Bounds<Pixels>,
    /// GPUI says only by how much it moves.
    finger: Point<Pixels>,
    /// A drag just ended. The press that comes with its end is none.
    was_dragged: bool,
}

impl State {
    const fn start(&mut self, from: Point<Pixels>) {
        self.hold = Hold::Undecided { from };
        self.was_dragged = false;
    }

    /// Whether the thumb follows it now.
    fn go(&mut self, to: Point<Pixels>, count: usize) -> bool {
        match self.hold {
            Hold::Free => return false,
            Hold::Following { .. } => {}
            Hold::Undecided { from } => {
                let by = to - from;
                if f32::from(by.y).abs() >= GIVE_UP_AFTER {
                    self.hold = Hold::Free;
                    return false;
                }
                if f32::from(by.x).abs() < FOLLOW_AFTER {
                    return false;
                }
            }
        }
        let way = f32::from(self.band.size.width) - 2. * EDGE;
        let x = f32::from(to.x - self.band.left()) - EDGE;
        self.hold = Hold::Following {
            at: nearest(x, way, count),
        };
        true
    }

    /// It was let go. The place where the thumb was, if it followed.
    const fn end(&mut self) -> Option<usize> {
        let at = self.follows();
        self.hold = Hold::Free;
        self.was_dragged = at.is_some();
        at
    }

    const fn follows(&self) -> Option<usize> {
        match self.hold {
            Hold::Following { at } => Some(at),
            Hold::Free | Hold::Undecided { .. } => None,
        }
    }
}

/// A slider before it is drawn, so that its owner can tell where the thumb is.
pub struct Slider {
    name: Name,
    stops: Vec<Stop>,
    chosen: Option<usize>,
    state: Entity<State>,
}

impl Slider {
    /// `chosen` counts from 0. Without one the thumb is at the first place.
    pub fn new(
        name: Name,
        stops: Vec<Stop>,
        chosen: Option<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let id = Name::of(name.as_str(), "slider").shared();
        let state = window.use_keyed_state(id, cx, |_, _| State {
            hold: Hold::Free,
            band: Bounds::default(),
            finger: Point::default(),
            was_dragged: false,
        });
        Self {
            name,
            stops,
            chosen,
            state,
        }
    }

    /// The place that a drag is at, which nobody took yet.
    pub fn dragged_to(&self, cx: &App) -> Option<usize> {
        self.state.read(cx).follows()
    }

    /// Without `take` it is pale and stays as it is.
    pub fn draw(
        self,
        label: impl Into<SharedString>,
        take: Option<Take>,
        window: &Window,
        cx: &App,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let at = self.dragged_to(cx).or(self.chosen).unwrap_or(0);
        let band = div()
            .id(Name::of(self.name.as_str(), "band").shared())
            .relative()
            .h(px(BAND))
            .flex()
            .items_center()
            .child(self.track(at, theme))
            .child(self.targets(at, take.as_ref()));
        let is_disabled = take.is_none();
        let band = match take {
            Some(take) if self.stops.len() > 1 => self.follow(band, take),
            _ => band,
        };
        div()
            .named(self.name.clone())
            .aria_label(label.into())
            .when(is_disabled, |slider| slider.opacity(PALE))
            .child(band)
            .children(self.ends(theme, window))
    }

    fn track(&self, at: usize, theme: &Theme) -> Div {
        let colors = &theme.colors;
        let count = self.stops.len();
        let place = |at| relative(fraction(at, count));
        let filled = (at > 0).then(|| {
            let fill = div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(-EDGE))
                .right(px(-EDGE))
                .rounded(radius::FULL)
                .bg(colors.accent);
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(place(at))
                .child(fill)
        });
        let dots = (0..count).map(|dot| {
            let (color, opacity) = if dot < at {
                (colors.accent_foreground, 0.5)
            } else {
                (colors.foreground_extra_muted, 0.75)
            };
            div()
                .absolute()
                .top(px((TRACK - DOT) / 2.))
                .left(place(dot))
                .ml(px(-DOT / 2.))
                .size(px(DOT))
                .rounded(radius::FULL)
                .bg(color)
                .opacity(opacity)
        });
        let thumb = div()
            .named(Name::of(self.name.as_str(), "thumb"))
            .absolute()
            .top(px((TRACK - THUMB) / 2.))
            .left(place(at))
            .ml(px(-THUMB / 2.))
            .size(px(THUMB))
            .rounded(radius::FULL)
            .bg(Color::WHITE)
            .shadow(below_thumb());
        let way = div()
            .relative()
            .flex_1()
            .h_full()
            .children(filled)
            .children(dots)
            .child(thumb);
        div()
            .flex()
            .w_full()
            .h(px(TRACK))
            .px(px(EDGE))
            .rounded(radius::FULL)
            .overflow_hidden()
            .bg(colors.surface3)
            .child(way)
    }

    /// What can be pressed. All are equally wide, so their middles are not exactly at the dots.
    fn targets(&self, at: usize, take: Option<&Take>) -> Div {
        let targets = self.stops.iter().enumerate().map(|(place, stop)| {
            let target = div()
                .named(stop.name.clone())
                .role(Role::RadioButton)
                .aria_label(stop.label.clone())
                .aria_selected(place == at)
                .flex_1()
                .h_full();
            let target = Control::new(stop.name.clone(), target, Ring::Around(px(0.)));
            let Some(take) = take.cloned() else {
                return target.inert(true);
            };
            let (state, is_chosen) = (self.state.clone(), self.chosen == Some(place));
            target.on_click(Box::new(move |_, window, cx| {
                if !is_chosen && !state.read(cx).was_dragged {
                    take(place, window, cx);
                }
            }))
        });
        div().absolute().inset_0().flex().children(targets)
    }

    fn follow(&self, band: Stateful<Div>, take: Take) -> Stateful<Div> {
        let count = self.stops.len();
        let end = {
            let (state, chosen) = (self.state.clone(), self.chosen);
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let at = state.update(cx, |state, cx| {
                    cx.notify();
                    state.end()
                });
                if let Some(at) = at {
                    // The press comes before that, if there is one.
                    let state = state.clone();
                    window.defer(cx, move |_, cx| {
                        state.update(cx, |state, _| state.was_dragged = false);
                    });
                    if chosen != Some(at) {
                        take(at, window, cx);
                    }
                }
                at.is_some()
            })
        };
        let (pressed, fingered) = (self.state.clone(), self.state.clone());
        let (measured, moved) = (self.state.clone(), self.state.clone());
        let let_go = end.clone();
        let watch = canvas(
            move |bounds, _, cx| measured.update(cx, |state, _| state.band = bounds),
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() && moved.read(cx).hold != Hold::Free {
                        moved.update(cx, |state, cx| {
                            if event.pressed_button != Some(MouseButton::Left) {
                                state.hold = Hold::Free;
                            } else {
                                state.go(event.position, count);
                            }
                            cx.notify();
                        });
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        let_go(window, cx);
                    }
                });
            },
        );
        band.child(watch.absolute().inset_0())
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, _, cx: &mut App| {
                    pressed.update(cx, |state, _| state.start(event.position));
                },
            )
            .on_scroll(move |event, window, cx| {
                if hear_finger(event, &fingered, count, &*end, window, cx) {
                    cx.stop_propagation();
                }
            })
    }

    /// What the first and the last place are called.
    fn ends(&self, theme: &Theme, window: &Window) -> Option<Div> {
        let (first, last) = (self.stops.first()?, self.stops.last()?);
        let size = theme.font_sizes.sm;
        let label = |stop: &Stop| div().min_w_0().truncate().child(stop.label.clone());
        (first != last).then(|| {
            div()
                .mt_1()
                .px(px(2.))
                .flex()
                .items_center()
                .justify_between()
                .text_size(size)
                .line_height(line(size, window))
                .text_color(theme.colors.foreground_muted)
                .child(label(first))
                .child(label(last))
        })
    }
}

/// Whether the slider took what a finger did, so that nothing around it moves.
fn hear_finger(
    event: &ScrollEvent,
    state: &Entity<State>,
    count: usize,
    end: &dyn Fn(&mut Window, &mut App) -> bool,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if event.source != ScrollSource::Touch {
        return false;
    }
    let by = event.delta.pixel_delta(px(1.));
    match event.touch_phase {
        TouchPhase::Started | TouchPhase::Moved => state.update(cx, |state, cx| {
            if event.touch_phase == TouchPhase::Started {
                // It says where the finger came down.
                state.start(event.position);
                state.finger = event.position;
            }
            state.finger += by;
            cx.notify();
            state.go(state.finger, count)
        }),
        TouchPhase::Ended => {
            let was_dragged = end(window, cx);
            if was_dragged {
                window.defer(cx, end_momentum);
            }
            was_dragged
        }
        TouchPhase::Cancelled => state.update(cx, |state, cx| {
            cx.notify();
            // No press comes after that.
            matches!(
                std::mem::replace(&mut state.hold, Hold::Free),
                Hold::Following { .. }
            )
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Both are from the original's `stepped-slider-math.test.ts`.

    #[test]
    #[allow(clippy::float_cmp)]
    fn the_places_are_spread_over_the_way() {
        let expected = [(0, 0.), (2, 0.5), (4, 1.), (9, 1.)];
        for (at, place) in expected {
            assert_eq!(fraction(at, 5), place, "{at}");
        }
        assert_eq!(fraction(0, 1), 0.);
    }

    #[test]
    fn a_drag_is_at_the_nearest_place() {
        let expected = [
            (-20., 0),
            (0., 0),
            (24., 0),
            (26., 1),
            (100., 2),
            (190., 4),
            (260., 4),
        ];
        for (x, at) in expected {
            assert_eq!(nearest(x, 200., 5), at, "{x}");
        }
        assert_eq!(nearest(50., 0., 5), 0);
    }
}
