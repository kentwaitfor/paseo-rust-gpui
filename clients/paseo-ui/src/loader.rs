//! What moves while somebody waits.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{Animation, AnimationExt, App, Context, Global, Pixels, Task, Transformation, Window};
use gpui::{Div, div, percentage, px, svg};

use crate::color::Color;
use crate::names::{Name, Named};

pub const SYNCED_LOADER: Name = Name::new("synced-loader");

const DOTS: usize = 6;

/// Something that comes back to where it was, in steps.
#[derive(Debug, Clone, Copy)]
struct Round {
    time: Duration,
    steps: usize,
}

const DOTS_ROUND: Round = Round {
    time: Duration::from_millis(950),
    steps: DOTS,
};
/// Thirty steps in a second.
const RING_ROUND: Round = Round {
    time: Duration::from_millis(900),
    steps: 27,
};

/// For each step, how much there is to see of each dot.
const STEPS: [[f32; DOTS]; DOTS] = [
    [1., 0., 0.78, 0., 0.56, 0.34],
    [0.78, 1., 0.56, 0., 0.34, 0.],
    [0.56, 0.78, 0.34, 1., 0., 0.],
    [0.34, 0.56, 0., 0.78, 0., 1.],
    [0., 0.34, 0., 0.56, 1., 0.78],
    [0., 0., 1., 0.34, 0.78, 0.56],
];

/// Six dots that take turns, for an agent that works. All of them are at the same step.
#[derive(IntoElement)]
pub struct SyncedLoader {
    size: Pixels,
    color: Color,
}

impl SyncedLoader {
    pub fn new(size: Pixels, color: Color) -> Self {
        Self { size, color }
    }
}

struct Beat {
    step: usize,
    _next: Task<()>,
}

impl Beat {
    fn new(round: Round, cx: &Context<Self>) -> Self {
        let (step, rest) = round.step(cx);
        let wait = cx.background_executor().timer(rest);
        let next = cx.spawn(async move |beat, cx| {
            wait.await;
            let _ = beat.update(cx, |beat, cx| {
                *beat = Self::new(round, cx);
                cx.notify();
            });
        });
        Self { step, _next: next }
    }
}

/// The time since the first loader was drawn.
struct Clock(Box<dyn Fn(&App) -> Duration>);

impl Global for Clock {}

impl Round {
    /// The step that everything is at that goes round like this, and how long it lasts from now on.
    fn step(self, cx: &App) -> (usize, Duration) {
        let Self { time, steps } = self;
        let since = cx.global::<Clock>().0(cx);
        let into = since.as_micros() % time.as_micros();
        let step = into * steps as u128 / time.as_micros();
        let end = (step + 1) * time.as_micros() / steps as u128;
        let rest = Duration::from_micros((end - into) as u64).max(Duration::from_millis(1));
        (step as usize, rest)
    }

    /// Draws what uses it again at every step. It holds still for people who want less motion.
    fn follow(self, name: &'static str, window: &mut Window, cx: &mut App) -> usize {
        if cx.reduce_motion() {
            return 0;
        }
        if !cx.has_global::<Clock>() {
            let start = cx.background_executor().now();
            cx.set_global(Clock(Box::new(move |cx| {
                cx.background_executor().now() - start
            })));
        }
        let beat = window.use_keyed_state(name, cx, |_, cx| Beat::new(self, cx));
        beat.read(cx).step
    }
}

impl RenderOnce for SyncedLoader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let step = DOTS_ROUND.follow("synced-loader-beat", window, cx);
        let gap = (self.size * 0.12).round().max(px(1.));
        let dot = ((self.size - gap * 2.) / 3.).max(px(2.));
        let dots = STEPS[step].iter().enumerate().map(|(index, opacity)| {
            div()
                .absolute()
                .left((dot + gap) * (index % 2) as f32)
                .top((dot + gap) * (index / 2) as f32)
                .size(dot)
                .rounded_full()
                .bg(self.color)
                .opacity(*opacity)
        });
        div()
            .named(SYNCED_LOADER)
            .size(self.size)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .relative()
                    .w(dot * 2. + gap)
                    .h(dot * 3. + gap * 2.)
                    .children(dots),
            )
    }
}

pub const RUNNING_RING: Name = Name::new("status-ring");

/// A dot with a ring around it, on which a quarter goes round, for an agent that works. It is 12
/// points wide, and all of them turn together.
#[derive(IntoElement)]
pub struct RunningRing {
    color: Color,
}

impl RunningRing {
    pub fn new(color: Color) -> Self {
        Self { color }
    }
}

impl RenderOnce for RunningRing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        const RING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><circle cx="6" cy="6" r="5.25" fill="none" stroke="#000" stroke-width="1.5"/></svg>"##;
        const QUARTER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path d="M2.2877 2.2877A5.25 5.25 0 0 1 9.7123 2.2877" fill="none" stroke="#000" stroke-width="1.5"/></svg>"##;
        let step = RING_ROUND.follow("running-ring-beat", window, cx);
        let part = step as f32 / RING_ROUND.steps as f32;
        let drawing = |file: &str, opacity| {
            let drawing = svg().data(file.as_bytes()).absolute().inset_0().size_full();
            drawing.text_color(self.color).opacity(opacity)
        };
        div()
            .named(RUNNING_RING)
            .relative()
            .size(px(12.))
            .flex_none()
            .child(drawing(RING, 0.3))
            .child(
                drawing(QUARTER, 0.9).with_transformation(Transformation::rotate(percentage(part))),
            )
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .left(px(3.))
                    .size(px(6.))
                    .rounded_full()
                    .bg(self.color),
            )
    }
}

/// How large a [`spinner`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpinnerSize {
    /// Beside a row of small text.
    Tiniest,
    Tiny,
    Small,
    Large,
}

/// A ring with a part that goes round, for anything that loads.
pub fn spinner(name: Name, size: SpinnerSize, color: Color) -> impl IntoElement {
    let size = match size {
        SpinnerSize::Tiniest => px(9.8),
        SpinnerSize::Tiny => px(14.),
        SpinnerSize::Small => px(20.),
        SpinnerSize::Large => px(36.),
    };
    spinner_of(name, size, color)
}

/// As [`spinner`], in another size.
pub fn spinner_of(name: Name, size: Pixels, color: Color) -> impl IntoElement {
    const RING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" fill="none" stroke="#000" stroke-width="4">
<circle cx="16" cy="16" r="14" opacity="0.2"/>
<circle cx="16" cy="16" r="14" stroke-dasharray="80" stroke-dashoffset="60"/>
</svg>"##;
    let turn = Animation::new(Duration::from_millis(750)).repeat();
    div().named(name).size(size).flex_none().child(
        svg()
            .data(RING.as_bytes())
            .size(size)
            .text_color(color)
            .with_animation("turn", turn, |ring, part| {
                ring.with_transformation(Transformation::rotate(percentage(part)))
            }),
    )
}

/// Stands for something that is not there yet, and gets brighter and paler meanwhile.
pub fn pulsing(name: Name, shape: Div) -> impl IntoElement {
    let pulse = Animation::new(Duration::from_secs(2)).repeat();
    shape
        .named(name)
        .with_animation("pulse", pulse, |shape, part| {
            shape.opacity(0.4 + 0.4 * (1. - (2. * part - 1.).abs()))
        })
}
