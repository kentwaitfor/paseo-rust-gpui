//! How many cells a terminal has.

use std::time::Duration;

/// Rows and columns, of which there is always at least one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    rows: u32,
    columns: u32,
}

impl Size {
    pub const fn new(rows: u32, columns: u32) -> Option<Self> {
        if rows == 0 || columns == 0 {
            return None;
        }
        Some(Self { rows, columns })
    }

    pub fn rows(self) -> u32 {
        self.rows
    }

    pub fn columns(self) -> u32 {
        self.columns
    }

    /// The most cells that fit next to the scrollbar. `None` if there is no space, or if the size
    /// of a cell is not known yet. All are in pixels, and parts of them do not count.
    pub fn fitting(width: f32, height: f32, cell: (f32, f32), scrollbar: f32) -> Option<Self> {
        if width < 1. || height < 1. || cell.0 <= 0. || cell.1 <= 0. {
            return None;
        }
        // A cast stops at zero.
        let columns = ((width.trunc() - scrollbar) / cell.0) as u32;
        let rows = (height.trunc() / cell.1) as u32;
        Self::new(rows.max(1), columns.max(2))
    }
}

/// A size to tell the daemon about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resize {
    pub size: Size,
    pub claims: bool,
    /// Tell it even if nothing changed.
    pub forced: bool,
}

/// Waits until a size has settled. A claim is not lost to later changes that claim nothing.
#[derive(Debug, Default)]
pub struct Settling {
    waiting: Option<(Resize, Duration)>,
}

impl Settling {
    const PATIENCE: Duration = Duration::from_millis(100);

    /// `now` is on the steady clock, as everywhere here.
    pub fn change(&mut self, resize: Resize, now: Duration) {
        let (claimed, forced) = self.waiting.map_or((false, false), |(earlier, _)| {
            (earlier.claims, earlier.forced)
        });
        let resize = Resize {
            claims: resize.claims || claimed,
            forced: resize.forced || forced,
            ..resize
        };
        self.waiting = Some((resize, now + Self::PATIENCE));
    }

    pub fn wake_at(&self) -> Option<Duration> {
        self.waiting.map(|(_, at)| at)
    }

    pub fn settled(&mut self, now: Duration) -> Option<Resize> {
        let (resize, _) = self.waiting.take_if(|(_, at)| *at <= now)?;
        Some(resize)
    }

    pub fn cancel(&mut self) {
        self.waiting = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_fills_the_space_next_to_the_scrollbar() {
        let fitting = |width, height| Size::fitting(width, height, (8., 15.), 8.);
        assert_eq!(fitting(648.9, 374.9), Size::new(24, 80));
        assert_eq!(fitting(647.9, 375.), Size::new(25, 79));
        assert_eq!(fitting(5., 5.), Size::new(1, 2));
        assert_eq!(fitting(0., 300.), None);
    }

    #[test]
    fn only_the_last_size_counts_but_a_claim_stays() {
        let resize = |rows, claims| Resize {
            size: Size::new(rows, 80).unwrap(),
            claims,
            forced: false,
        };
        let ms = Duration::from_millis;
        let mut settling = Settling::default();
        settling.change(resize(24, true), ms(0));
        settling.change(resize(30, false), ms(60));
        assert_eq!(settling.settled(ms(100)), None);
        assert_eq!(settling.wake_at(), Some(ms(160)));
        assert_eq!(settling.settled(ms(160)), Some(resize(30, true)));
        assert_eq!(settling.wake_at(), None);
    }
}
