//! Tells of files that the user keeps on the own device.
//!
//! As in the original, there is one to see, at the bottom over everything else: the one that began
//! last. It goes a while after it is done, and then the one before it is there.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, FontWeight, Global, Pixels, Role, SharedString,
    Stateful, Task, Window, div, px, relative,
};

use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::{Sizing, Viewport};
use crate::loader::{SpinnerSize, spinner};
use crate::names::{Name, Named};
use crate::system_view::covers;
use crate::theme::{ActiveTheme, Theme, radius};
use crate::toast::{shadow, sizing};

/// None of these are in Paseo, where they have no names.
pub const DOWNLOAD: Name = Name::new("download-toast");
pub const STATUS: Name = Name::new("download-toast-status");
pub const DISMISS: Name = Name::new("download-toast-dismiss");
const SPINNER: Name = Name::new("download-toast-spinner");

const STAYS: Duration = Duration::from_secs(3);
const EDGE: f32 = 16.;
const ICON: Pixels = px(18.);
const BAR: Pixels = px(3.);

/// How far a download is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    part: f64,
    /// Bytes in a second.
    speed: f64,
    seconds_left: f64,
}

impl Progress {
    /// `None` if there is nothing to come.
    #[must_use]
    pub fn new(done: u64, all: u64, took: Duration) -> Option<Self> {
        if all == 0 {
            return None;
        }
        let took = took.as_secs_f64();
        let speed = if took > 0. { done as f64 / took } else { 0. };
        let left = all.saturating_sub(done) as f64;
        Some(Self {
            part: done as f64 / all as f64,
            speed,
            seconds_left: if speed > 0. { left / speed } else { 0. },
        })
    }

    fn percent(self) -> f64 {
        (self.part * 100.).round()
    }

    fn text(self) -> String {
        const KILO: f64 = 1024.;
        let speed = match self.speed {
            speed if speed < KILO => format!("{} B/s", speed.round()),
            speed if speed < KILO * KILO => format!("{:.1} KB/s", speed / KILO),
            speed => format!("{:.1} MB/s", speed / (KILO * KILO)),
        };
        let left = match self.seconds_left {
            left if left < 1. => "< 1s".into(),
            left if left < 60. => format!("{}s", left.round()),
            left => format!("{}m {}s", (left / 60.).floor(), (left % 60.).round()),
        };
        format!("{}% · {speed} · {left}", self.percent())
    }
}

#[derive(Debug, Clone, PartialEq)]
enum State {
    Running(Option<Progress>),
    Complete,
    Failed(SharedString),
}

/// One of the downloads since the app started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Id(u64);

struct Download {
    id: Id,
    name: SharedString,
    state: State,
}

/// Tells that a file is on its way.
pub fn begin(name: impl Into<SharedString>, cx: &mut App) -> Id {
    let name = name.into();
    Downloads::of(cx).update(cx, |downloads, cx| {
        downloads.count += 1;
        let id = Id(downloads.count);
        let state = State::Running(None);
        downloads.all.push(Download { id, name, state });
        downloads.changed(cx);
        id
    })
}

pub fn progress(id: Id, progress: Progress, cx: &mut App) {
    become_(id, State::Running(Some(progress)), cx);
}

/// All of it is here, or an error says why not.
pub fn end(id: Id, result: Result<(), String>, cx: &mut App) {
    let state = match result {
        Ok(()) => State::Complete,
        Err(why) => State::Failed(why.into()),
    };
    become_(id, state, cx);
}

fn become_(id: Id, state: State, cx: &mut App) {
    Downloads::of(cx).update(cx, |downloads, cx| {
        let mut all = downloads.all.iter_mut();
        if let Some(download) = all.find(|download| download.id == id) {
            download.state = state;
            downloads.changed(cx);
        }
    });
}

pub(crate) fn init(cx: &mut App) {
    let downloads = cx.new(|_| Downloads {
        all: vec![],
        count: 0,
        leaving: None,
    });
    cx.set_global(Handle(downloads));
}

struct Handle(Entity<Downloads>);

impl Global for Handle {}

/// Those that nobody took away yet. The shell draws the last one.
pub(crate) struct Downloads {
    all: Vec<Download>,
    count: u64,
    /// Takes the last one away once it was done for a while.
    leaving: Option<(Id, Task<()>)>,
}

impl Downloads {
    pub(crate) fn of(cx: &App) -> Entity<Self> {
        cx.global::<Handle>().0.clone()
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let done = self
            .all
            .last()
            .filter(|last| !matches!(last.state, State::Running(_)));
        let Some(id) = done.map(|last| last.id) else {
            self.leaving = None;
            return;
        };
        if self
            .leaving
            .as_ref()
            .is_some_and(|(leaves, _)| *leaves == id)
        {
            return;
        }
        let wait = cx.background_executor().timer(STAYS);
        let leaves = cx.spawn(async move |downloads, cx| {
            wait.await;
            let _ = downloads.update(cx, |downloads, cx| {
                if let Some((_, own)) = downloads.leaving.take() {
                    // This is what runs now, so it must not end here.
                    own.detach();
                }
                downloads.dismiss(id, cx);
            });
        });
        self.leaving = Some((id, leaves));
    }

    fn dismiss(&mut self, id: Id, cx: &mut Context<Self>) {
        self.all.retain(|download| download.id != id);
        self.changed(cx);
    }
}

impl Render for Downloads {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().children(self.all.last().map(|download| card(download, window, cx)))
    }
}

fn card(download: &Download, window: &Window, cx: &Context<Downloads>) -> Stateful<Div> {
    let theme = cx.theme();
    let sizing = sizing(window);
    let sizes = &theme.font_sizes;
    let (status, bar) = match &download.state {
        State::Running(Some(progress)) => (progress.text().into(), Some(progress.percent())),
        State::Running(None) => ("Starting...".into(), None),
        State::Complete => ("Download complete".into(), None),
        State::Failed(why) => (why.clone(), None),
    };
    let texts = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .truncate()
                .text_size(sizes.base)
                .line_height(line_height(sizes.base, window))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.colors.foreground)
                .child(download.name.clone()),
        )
        .child(
            div()
                .named(STATUS)
                .role(Role::Status)
                .aria_label(status.clone())
                .text_size(sizes.sm)
                .line_height(line_height(sizes.sm, window))
                .text_color(theme.colors.foreground_muted)
                .child(status),
        )
        .children(bar.map(|percent| draw_bar(percent, theme)));
    let id = download.id;
    let is_done = !matches!(download.state, State::Running(_));
    div()
        .named(DOWNLOAD)
        .occlude()
        .w_full()
        .flex()
        .items_center()
        .gap_3()
        .py_3()
        .px_4()
        .rounded(radius::LG)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.surface2)
        .child(covers(radius::LG))
        .shadow(shadow(theme))
        .child(mark(&download.state, sizing, theme))
        .child(texts)
        .when(is_done, |card| {
            let cross = Icon::X.draw(px(16.), sizing);
            card.child(
                div()
                    .named(DISMISS)
                    .role(Role::Button)
                    .aria_label("Dismiss")
                    .flex_none()
                    .p_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |downloads, _, _, cx| downloads.dismiss(id, cx)))
                    .child(cross.text_color(theme.colors.foreground_muted)),
            )
        })
}

fn mark(state: &State, sizing: Sizing, theme: &Theme) -> AnyElement {
    let colors = &theme.colors;
    let (icon, color) = match state {
        State::Running(_) => {
            return spinner(SPINNER, SpinnerSize::Small, colors.foreground).into_any_element();
        }
        State::Complete => (Icon::Check, colors.primary),
        State::Failed(_) => (Icon::CircleX, colors.destructive),
    };
    let icon = icon.draw(ICON, sizing).text_color(color);
    icon.into_any_element()
}

/// As in the original, what is still to come has the color of the card.
fn draw_bar(percent: f64, theme: &Theme) -> Div {
    div()
        .mt_1()
        .h(BAR)
        .rounded(radius::FULL)
        .overflow_hidden()
        .bg(theme.colors.surface2)
        .child(
            div()
                .h_full()
                .w(relative(percent as f32 / 100.))
                .rounded(radius::FULL)
                .bg(theme.colors.primary),
        )
}

pub(crate) fn place(viewport: &Viewport) -> Div {
    div()
        .absolute()
        .left(px(EDGE))
        .right(px(EDGE))
        .bottom(px(EDGE + viewport.safe_area.bottom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_told_as_in_the_original() {
        let text = |done, all, seconds| {
            let progress = Progress::new(done, all, Duration::from_secs(seconds));
            progress.map(Progress::text)
        };
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(text(500, 1000, 1), some("50% · 500 B/s · 1s"));
        assert_eq!(text(1536, 153_600, 1), some("1% · 1.5 KB/s · 1m 39s"));
        assert_eq!(text(5 << 20, 6 << 20, 2), some("83% · 2.5 MB/s · < 1s"));
        assert_eq!(text(0, 10, 0), some("0% · 0 B/s · < 1s"));
        assert_eq!(text(0, 0, 1), None);
    }
}
