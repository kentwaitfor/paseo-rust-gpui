//! When a blinking cursor is out of sight. Written after xterm.js.

use std::time::Duration;

const INTERVAL: Duration = Duration::from_millis(600);
/// Then it stays, until the terminal gets the focus again.
const TIRED: Duration = Duration::from_secs(5 * 60);

/// It stands still without the focus.
#[derive(Debug, Clone, Copy, Default)]
pub struct Blinking(Option<Times>);

#[derive(Debug, Clone, Copy)]
struct Times {
    seen: Duration,
    ends: Duration,
}

impl Blinking {
    pub fn start(&mut self, now: Duration) {
        self.0 = Some(Times {
            seen: now,
            ends: now + TIRED,
        });
    }

    pub fn stop(&mut self) {
        self.0 = None;
    }

    /// The cursor moved, so it has to be seen.
    pub fn show(&mut self, now: Duration) {
        if let Some(times) = &mut self.0 {
            times.seen = now;
        }
    }

    pub fn is_out(&self, now: Duration) -> bool {
        self.0
            .is_some_and(|times| now < times.ends && times.passed(now) % 2 == 1)
    }

    /// When it comes or goes next.
    pub fn wake_at(&self, now: Duration) -> Option<Duration> {
        let times = self.0.filter(|times| now < times.ends)?;
        let next = times.seen + INTERVAL * (times.passed(now) + 1);
        Some(next.min(times.ends))
    }
}

impl Times {
    fn passed(self, now: Duration) -> u32 {
        (now.saturating_sub(self.seen).as_millis() / INTERVAL.as_millis()) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_blinks_until_it_is_tired() {
        let ms = Duration::from_millis;
        let mut blinking = Blinking::default();
        assert_eq!(blinking.wake_at(ms(0)), None);
        blinking.start(ms(0));
        assert!(!blinking.is_out(ms(599)));
        assert!(blinking.is_out(ms(600)));
        blinking.show(ms(700));
        assert!(!blinking.is_out(ms(700)));
        assert_eq!(blinking.wake_at(ms(700)), Some(ms(1300)));
        assert_eq!(blinking.wake_at(TIRED), None);
        assert!(!blinking.is_out(TIRED + ms(700)));
    }
}
