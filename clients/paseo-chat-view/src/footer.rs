//! What stands at the end of a turn.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Context, FontFeatures, Pixels, Role, SharedString, Stateful, Task, Window, div, px,
    relative,
};
use gpui::{Div, IntoElement};
use jiff::Zoned;
use paseo_chat::Footer;
use paseo_client::chat::{Content, Time};
use paseo_ui::control::Control;
use paseo_ui::loader::SyncedLoader;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::ActiveTheme;

use crate::copy::CopyButton;
use crate::names;
use crate::stats::StatsButton;
use crate::when::when;

/// The size of texts that tell about messages.
pub(crate) const DETAILS: Pixels = px(13.);
const HEIGHT: Pixels = px(24.);
/// The free space at its end.
pub(crate) const SPACE_BELOW: Pixels = px(32.);
/// How long a tap shows when a turn ended.
const REVEAL: Duration = Duration::from_secs(3);

/// The time where the user is.
pub(crate) type Clock = Rc<dyn Fn(&App) -> Zoned>;

fn slot() -> Div {
    div()
        .mt_5()
        .pb(SPACE_BELOW)
        .w_full()
        .min_h(HEIGHT + SPACE_BELOW)
        .flex()
        .items_center()
}

/// A button as high as the row.
fn action(button: impl IntoElement) -> Div {
    div()
        .h(HEIGHT)
        .flex()
        .flex_none()
        .items_center()
        .child(button)
}

/// `fork` is the button that goes on from here in another chat.
pub(crate) fn completed(
    footer: &Footer,
    fork: Option<Control>,
    now: &Zoned,
    cx: &App,
) -> Stateful<Div> {
    let replies = footer.replies.clone();
    let copies = !replies.is_empty();
    let copy = CopyButton::new(names::copy_turn(&footer.id), "Copy turn", move || {
        let replies = replies.iter().filter_map(|row| match &row.content {
            Content::Reply(reply) => Some(reply.text.as_str()),
            _ => None,
        });
        replies.collect::<Vec<_>>().join("\n\n")
    });
    let label = footer.timing.map(|timing| Label {
        name: names::turn_time(&footer.id),
        took: timing
            .took
            .map(|took| format!("Worked for {}", duration(took)).into()),
        ended: when(timing.ended, now).into(),
        is_finger: Pointer::of(cx).is_finger(),
    });
    slot()
        .child(
            div()
                .w_full()
                .flex()
                .items_start()
                .gap_2()
                .min_h(HEIGHT)
                .when(copies, |row| {
                    let copy = div().flex_none().ml(px(-4.)).child(copy);
                    row.child(action(copy))
                })
                .children(fork.map(action))
                .when(!footer.metrics.is_empty(), |row| {
                    let stats = StatsButton::new(&footer.id, &footer.metrics);
                    row.child(action(stats))
                })
                .children(label),
        )
        .named(names::footer(&footer.id))
}

/// How long a turn took, and in its place when it ended while the mouse is on it or after a tap.
#[derive(IntoElement)]
struct Label {
    name: Name,
    took: Option<SharedString>,
    ended: SharedString,
    is_finger: bool,
}

/// Set for a while after a tap.
type Tapped = Option<Task<()>>;

impl RenderOnce for Label {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            name,
            took,
            ended,
            is_finger,
        } = self;
        let label = |text: SharedString| {
            div()
                .w_full()
                .flex_none()
                .text_size(DETAILS)
                .text_color(cx.theme().colors.foreground_muted)
                .child(text)
        };
        let place = div().flex_1().min_w_0().min_h(HEIGHT).flex().items_center();
        let Some(took) = took else {
            return place.child(label(ended)).named(name);
        };
        let spoken = format!("{took}, ended {ended}");
        let (took, ended) = (label(took), label(ended).ml(relative(-1.)));
        let key = SharedString::from(name.as_str().to_owned());
        let tapped = window.use_keyed_state(key.clone(), cx, |_, _| Tapped::None);
        let (took, ended) = if is_finger {
            match tapped.read(cx) {
                Some(_) => (took.opacity(0.), ended),
                None => (took, ended.opacity(0.)),
            }
        } else {
            (
                took.group_hover(key.clone(), |style| style.opacity(0.)),
                ended
                    .opacity(0.)
                    .group_hover(key.clone(), |style| style.opacity(1.)),
            )
        };
        place
            .group(key)
            .child(took)
            .child(ended)
            .named(name)
            .role(Role::Button)
            .aria_label(spoken)
            .when(is_finger, |label| {
                label.on_click(move |_, _, cx| {
                    tapped.update(cx, |tapped, cx| {
                        *tapped = tapped.is_none().then(|| Self::untap(cx));
                        cx.notify();
                    });
                })
            })
    }
}

impl Label {
    fn untap(cx: &Context<Tapped>) -> Task<()> {
        let wait = cx.background_executor().timer(REVEAL);
        cx.spawn(async move |tapped, cx| {
            wait.await;
            let _ = tapped.update(cx, |tapped, cx| {
                *tapped = None;
                cx.notify();
            });
        })
    }
}

pub(crate) fn working(
    fork: Option<Control>,
    since: Option<Time>,
    clock: Clock,
    cx: &App,
) -> Stateful<Div> {
    slot()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .h(HEIGHT)
                .child(
                    div()
                        .ml(px(-2.))
                        .child(SyncedLoader::new(px(14.), cx.theme().colors.foreground)),
                )
                .children(fork)
                .children(since.map(|since| Elapsed { since, clock })),
        )
        .named(names::WORKING)
}

/// How long the turn has been running.
#[derive(IntoElement)]
struct Elapsed {
    since: Time,
    clock: Clock,
}

struct Second(#[expect(dead_code, reason = "it stops when it is dropped")] Task<()>);

impl Second {
    fn new(cx: &Context<Self>) -> Self {
        let wait = cx.background_executor().timer(Duration::from_secs(1));
        Self(cx.spawn(async move |second, cx| {
            wait.await;
            let _ = second.update(cx, |second, cx| {
                *second = Self::new(cx);
                cx.notify();
            });
        }))
    }
}

impl RenderOnce for Elapsed {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        window.use_keyed_state("elapsed-second", cx, |_, cx| Second::new(cx));
        let millis = (self.clock)(cx)
            .timestamp()
            .as_millisecond()
            .saturating_sub(self.since.0);
        let elapsed = Duration::from_millis(millis.try_into().unwrap_or_default());
        let mut text = div()
            .text_size(DETAILS)
            .text_color(cx.theme().colors.foreground_muted)
            .child(SharedString::from(duration(elapsed)))
            .named(names::WORKING_ELAPSED);
        text.text_style().font_features =
            Some(FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])));
        text
    }
}

/// Such as "47s", "2m 12s" or "1h 5m".
pub(crate) fn duration(time: Duration) -> String {
    let seconds = time.as_secs();
    let (minutes, hours) = (seconds / 60, seconds / 3600);
    match (hours, minutes % 60, seconds % 60) {
        (0, 0, seconds) => format!("{seconds}s"),
        (0, minutes, 0) => format!("{minutes}m"),
        (0, minutes, seconds) => format!("{minutes}m {seconds}s"),
        (hours, 0, _) => format!("{hours}h"),
        (hours, minutes, _) => format!("{hours}h {minutes}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duration_has_two_parts_at_most() {
        for (seconds, text) in [
            (0, "0s"),
            (47, "47s"),
            (60, "1m"),
            (132, "2m 12s"),
            (3600, "1h"),
            (3659, "1h"),
            (3900, "1h 5m"),
            (90_000, "25h"),
        ] {
            assert_eq!(duration(Duration::from_secs(seconds)), text);
        }
    }
}
