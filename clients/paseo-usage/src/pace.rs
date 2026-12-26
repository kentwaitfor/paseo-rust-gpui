//! Whether a window lasts until it resets.

use jiff::Timestamp;

use crate::report::Window;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    Unknown,
    /// Nothing is left.
    Reached,
    RunsOut(Timestamp),
    OnTrack,
    /// It lasts, but only just.
    Tight,
}

/// An estimate from how much was used on average up to `observed_at`. The clock only ends it.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "Milliseconds of our time are exact in it"
)]
pub fn pace(window: &Window, observed_at: Option<Timestamp>, now: Timestamp) -> Pace {
    let Some(sampled) = observed_at else {
        return Pace::Unknown;
    };
    let reset = window.resets_at;
    if reset.is_some_and(|reset| reset <= now) {
        return Pace::Unknown;
    }
    let used = window.used();
    if used.is_some_and(|used| used >= 100.) {
        return Pace::Reached;
    }
    if let Some(at) = window.runs_out_at
        && reset.is_none_or(|reset| at < reset)
    {
        return Pace::RunsOut(at);
    }
    let (Some(reset), Some(used)) = (reset, used.filter(|used| *used >= 0.)) else {
        return Pace::Unknown;
    };
    let (reset, sampled) = (
        reset.as_millisecond() as f64,
        sampled.as_millisecond() as f64,
    );
    let duration = window.seconds.unwrap_or(0.) * 1000.;
    let elapsed = sampled - (reset - duration);
    // It waits for a first sample, but not for hours if the window lasts several days.
    let least = (duration * 0.01).clamp(60_000., 3_600_000.);
    if sampled >= reset || elapsed < least {
        return Pace::Unknown;
    }
    let at_reset = used / elapsed * duration;
    if at_reset > 100. {
        let at = sampled + (100. - used) / used * elapsed;
        return Timestamp::from_millisecond(at as i64).map_or(Pace::Unknown, Pace::RunsOut);
    }
    if at_reset >= 90. {
        Pace::Tight
    } else {
        Pace::OnTrack
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> Timestamp {
        format!("2026-11-20T{time}:00Z").parse().unwrap()
    }

    fn window() -> Window {
        Window {
            id: "five_hour".into(),
            seconds: Some(18_000.),
            used: Some(65.),
            resets_at: Some(at("15:00")),
            ..Window::default()
        }
    }

    #[test]
    fn the_estimate_stays_until_the_next_reading() {
        let estimate = Pace::RunsOut("2026-11-20T13:04:36.923Z".parse().unwrap());
        for now in ["12:00", "12:30"] {
            assert_eq!(pace(&window(), Some(at("12:00")), at(now)), estimate);
        }
        assert_eq!(pace(&window(), Some(at("13:30")), at("13:30")), Pace::Tight);
        let left = Window {
            used: None,
            remaining: Some(35.),
            ..window()
        };
        assert_eq!(pace(&left, Some(at("14:00")), at("14:00")), Pace::OnTrack);
    }

    #[test]
    fn a_week_has_an_estimate_after_an_hour() {
        let time = |text: &str| text.parse::<Timestamp>().unwrap();
        let weekly = Window {
            seconds: Some(604_800.),
            used: Some(6.),
            resets_at: Some(time("2026-11-28T08:48:17Z")),
            ..Window::default()
        };
        assert_eq!(
            pace(
                &weekly,
                Some(time("2026-11-21T10:28:17Z")),
                time("2026-11-21T10:33:03Z")
            ),
            Pace::RunsOut(time("2026-11-22T12:34:57Z"))
        );
    }

    #[test]
    fn it_needs_times_and_a_reading_that_counts() {
        let (sampled, now) = (Some(at("12:00")), at("12:00"));
        let timeless = Window {
            seconds: None,
            ..window()
        };
        assert_eq!(pace(&timeless, sampled, now), Pace::Unknown);
        assert_eq!(pace(&window(), None, now), Pace::Unknown);
        assert_eq!(pace(&window(), Some(at("10:01")), now), Pace::Unknown);
        assert_eq!(pace(&window(), sampled, at("15:00")), Pace::Unknown);
        let full = Window {
            used: Some(100.),
            ..window()
        };
        assert_eq!(pace(&full, sampled, now), Pace::Reached);
    }

    #[test]
    fn what_the_source_foretells_comes_first() {
        let told = Window {
            runs_out_at: Some(at("14:00")),
            used: Some(1.),
            ..window()
        };
        let sampled = Some(at("12:00"));
        assert_eq!(
            pace(&told, sampled, at("12:00")),
            Pace::RunsOut(at("14:00"))
        );
        let late = Window {
            runs_out_at: Some(at("16:00")),
            ..told
        };
        assert_eq!(pace(&late, sampled, at("12:00")), Pace::OnTrack);
    }
}
