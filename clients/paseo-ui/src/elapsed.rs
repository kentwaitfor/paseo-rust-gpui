//! How long something has been going on, as a text that follows the clock.

use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, FontFeatures, SharedString, Task, Window, div};

/// It has the size and the color of the text around it.
#[derive(IntoElement)]
pub struct Elapsed {
    before: SharedString,
    so_far: Box<dyn Fn(&App) -> Duration>,
}

impl Elapsed {
    pub fn new(so_far: impl Fn(&App) -> Duration + 'static) -> Self {
        Self {
            before: SharedString::default(),
            so_far: Box::new(so_far),
        }
    }

    /// A text on the same line.
    #[must_use]
    pub fn after(mut self, text: impl Into<SharedString>) -> Self {
        self.before = text.into();
        self
    }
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
        let text = format!("{}{}", self.before, duration((self.so_far)(cx)));
        let mut line = div().child(SharedString::from(text));
        // The digits are equally wide, so that nothing moves.
        line.text_style().font_features = Some(FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
        line
    }
}

/// Such as "47s", "2m 12s" or "1h 5m".
pub fn duration(time: Duration) -> String {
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
