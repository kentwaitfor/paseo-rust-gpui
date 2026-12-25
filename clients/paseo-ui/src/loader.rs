//! What moves while somebody waits.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{Animation, AnimationExt, App, Context, Global, Pixels, Task, Transformation, Window};
use gpui::{div, percentage, px, svg};

use crate::color::Color;
use crate::names::{Name, Named};

pub const SYNCED_LOADER: Name = Name::new("synced-loader");

const DOTS: usize = 6;
const CYCLE: Duration = Duration::from_millis(950);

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
    fn new(cx: &Context<Self>) -> Self {
        let (step, rest) = step(cx);
        let wait = cx.background_executor().timer(rest);
        let next = cx.spawn(async move |beat, cx| {
            wait.await;
            let _ = beat.update(cx, |beat, cx| {
                *beat = Self::new(cx);
                cx.notify();
            });
        });
        Self { step, _next: next }
    }
}

/// The time since the first loader was drawn.
struct Clock(Box<dyn Fn(&App) -> Duration>);

impl Global for Clock {}

/// The step that every loader is at, and how long it lasts from now on.
fn step(cx: &App) -> (usize, Duration) {
    let since = cx.global::<Clock>().0(cx);
    let into = since.as_micros() % CYCLE.as_micros();
    let step = into * DOTS as u128 / CYCLE.as_micros();
    let end = (step + 1) * CYCLE.as_micros() / DOTS as u128;
    let rest = Duration::from_micros((end - into) as u64).max(Duration::from_millis(1));
    (step as usize, rest)
}

impl RenderOnce for SyncedLoader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !cx.has_global::<Clock>() {
            let start = cx.background_executor().now();
            cx.set_global(Clock(Box::new(move |cx| {
                cx.background_executor().now() - start
            })));
        }
        let beat = window.use_keyed_state("synced-loader-beat", cx, |_, cx| Beat::new(cx));
        let step = beat.read(cx).step;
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

/// How large a [`spinner`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpinnerSize {
    Small,
    Large,
}

/// A ring with a part that goes round, for anything that loads.
pub fn spinner(name: Name, size: SpinnerSize, color: Color) -> impl IntoElement {
    let size = match size {
        SpinnerSize::Small => px(20.),
        SpinnerSize::Large => px(36.),
    };
    spinner_of(name, size, color)
}

pub(crate) fn spinner_of(name: Name, size: Pixels, color: Color) -> impl IntoElement {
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
