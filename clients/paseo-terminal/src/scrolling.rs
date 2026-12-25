//! Which rows are in view, and the scrollbar next to them. Written after the viewport of xterm.js.
//! Lengths are in points.

use std::time::Duration;

/// How much there is to scroll through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    pub history: usize,
    pub rows: usize,
    /// The height of a row.
    pub line: f64,
}

impl Extent {
    fn within(self, place: f64) -> f64 {
        place.clamp(0., self.history as f64 * self.line)
    }

    fn seen(self) -> f64 {
        self.rows as f64 * self.line
    }
}

#[derive(Debug, Clone, Default)]
pub struct Scroll {
    /// The first row in view.
    row: usize,
    /// How far down it is, or was. Movements that are less than a row add up here.
    place: f64,
    /// Where it was to go, which can be too far.
    asked: f64,
    /// The person scrolled up, so new output does not move the view.
    held: bool,
    /// The row to which the person scrolled last.
    chosen: Option<usize>,
}

impl Scroll {
    pub fn row(&self) -> usize {
        self.row
    }

    pub fn place(&self) -> f64 {
        self.place
    }

    /// Whether anything moved.
    pub fn by_rows(&mut self, rows: isize, extent: Extent) -> bool {
        self.to(self.place + rows as f64 * extent.line, extent)
    }

    pub fn to_end(&mut self, extent: Extent) -> bool {
        if self.row == extent.history {
            return false;
        }
        self.held = false;
        self.chosen = Some(extent.history);
        self.show(extent.history, extent)
    }

    /// `up` is in steps of a mouse wheel.
    pub fn by_wheel(&mut self, up: f64, fast: bool, extent: Extent) -> bool {
        const STEP: f64 = 50.;
        const FAST: f64 = 5.;
        let up = STEP * up * if fast { FAST } else { 1. };
        let whole = if up < 0. { up.floor() } else { up.ceil() };
        let place = extent.within(self.place - whole);
        place != self.place && self.to(place, extent)
    }

    pub fn to(&mut self, place: f64, extent: Extent) -> bool {
        let asked = place;
        let place = extent.within(asked);
        if place == self.place && asked == self.asked {
            return false;
        }
        (self.place, self.asked) = (place, asked);
        let row = ((place / extent.line).round() as usize).min(extent.history);
        if row < self.row {
            self.held = true;
        } else if row > self.row && row == extent.history {
            self.held = false;
        }
        if row != self.row {
            self.chosen = Some(row);
        }
        self.row = row;
        true
    }

    /// The view follows the output again.
    pub fn let_go(&mut self) {
        self.held = false;
    }

    /// After output, of which `forgotten` rows were dropped from the top. `history` is how many
    /// rows were above the screen before.
    pub fn follow(&mut self, history: usize, forgotten: usize, extent: Extent) -> bool {
        let row = if self.held {
            self.row.saturating_sub(forgotten).min(extent.history)
        } else {
            extent.history
        };
        let (earlier, place) = (self.row, self.place);
        let moved = self.show(row, extent);
        // In the original, the scrollbar misses the step that comes to the row chosen last.
        if moved && self.chosen == Some(row) {
            let step = if row > earlier { -1. } else { 1. };
            self.place = extent.within(match row.abs_diff(earlier) {
                1 if extent.history > history => earlier as f64 * extent.line,
                1 => place,
                _ => self.place + step * extent.line,
            });
        }
        self.place = extent.within(self.place);
        self.asked = self.place;
        moved
    }

    /// After the number of rows or that of columns changed. If the view is not at the end, its first
    /// row keeps its number when lines are broken elsewhere, so it can show other text then.
    pub fn resized(&mut self, before: Extent, forgotten: usize, extent: Extent) {
        self.row = if self.row == before.history {
            extent.history
        } else if before.rows == extent.rows {
            self.row.min(extent.history)
        } else {
            // Rows came from the history or went there, before the first ones were dropped.
            let moved = (extent.history + forgotten) as isize - before.history as isize;
            let row = self.row.saturating_add_signed(moved);
            row.saturating_sub(forgotten).min(extent.history)
        };
        // The original leaves the scrollbar where it was if the person ever used it.
        self.place = match self.chosen {
            Some(_) => extent.within(self.place),
            None => self.row as f64 * extent.line,
        };
        self.asked = self.place;
    }

    /// This row is the first in view from now on, on another screen or in another font.
    pub fn show_row(&mut self, row: usize, extent: Extent) {
        self.chosen = None;
        self.row = row;
        self.place = row as f64 * extent.line;
        self.asked = self.place;
    }

    fn show(&mut self, row: usize, extent: Extent) -> bool {
        let moved = row != self.row;
        if moved || self.chosen != Some(row) {
            self.row = row;
            self.place = row as f64 * extent.line;
        }
        self.asked = self.place;
        moved
    }
}

/// How many rows to scroll every [`DRAG_INTERVAL`] while the mouse selects above or below the
/// text. `y` counts from the top of the text.
pub fn speed_outside(y: f64, extent: Extent) -> isize {
    const FAR: f64 = 50.;
    const MOST: f64 = 15.;
    let outside = if y < 0. {
        y
    } else {
        (y - extent.seen()).max(0.)
    };
    if outside == 0. {
        return 0;
    }
    let part = (outside / FAR).clamp(-1., 1.);
    // A half goes up, also below zero.
    (part.signum() + (part * (MOST - 1.) + 0.5).floor()) as isize
}

pub const DRAG_INTERVAL: Duration = Duration::from_millis(50);

/// The part of the scrollbar that shows where the view is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slider {
    pub top: f64,
    pub height: f64,
    /// How far it moves for each point of the text.
    ratio: f64,
}

impl Slider {
    pub const WIDTH: f64 = 8.;

    /// `None` if everything is in view.
    pub fn of(scroll: &Scroll, extent: Extent) -> Option<Self> {
        const LEAST: f64 = 20.;
        let seen = extent.seen().round();
        let all = ((extent.history + extent.rows) as f64 * extent.line).round();
        if all <= seen {
            return None;
        }
        let height = (seen * seen / all).floor().max(LEAST);
        let ratio = (seen - height) / (all - seen);
        Some(Self {
            top: (scroll.place.round() * ratio).round(),
            height,
            ratio,
        })
    }

    pub fn is_at(&self, y: f64) -> bool {
        (self.top..=self.top + self.height).contains(&y)
    }

    /// Where the text goes if the slider is put with its middle here.
    pub fn place_for(&self, y: f64) -> f64 {
        ((y - self.height / 2.) / self.ratio).round()
    }

    /// Where the text goes if the slider is dragged from here.
    pub fn dragged(&self, by: f64) -> f64 {
        ((self.top + by) / self.ratio).round()
    }
}

/// When the scrollbar shows: while the mouse is over the terminal, and shortly after it scrolled.
#[derive(Debug, Clone, Default)]
pub struct Reveal {
    over: bool,
    dragged: bool,
    hides_at: Option<Duration>,
    shows: bool,
    /// When this began, and how much of it was to be seen then.
    since: Option<(Duration, f32)>,
}

impl Reveal {
    const PATIENCE: Duration = Duration::from_millis(500);
    const IN: Duration = Duration::from_millis(100);
    const OUT: Duration = Duration::from_millis(800);

    pub fn mouse(&mut self, over: bool, now: Duration) {
        if over != self.over {
            self.over = over;
            self.update(over, now);
        }
    }

    pub fn dragged(&mut self, dragged: bool, now: Duration) {
        self.dragged = dragged;
        self.update(dragged, now);
    }

    pub fn scrolled(&mut self, now: Duration) {
        self.update(true, now);
        if !self.stays() {
            self.hides_at = Some(now + Self::PATIENCE);
        }
    }

    /// To be called at [`Self::wake_at`].
    pub fn tick(&mut self, now: Duration) {
        if self.hides_at.take_if(|at| *at <= now).is_some() {
            self.update(false, now);
        }
    }

    pub fn wake_at(&self) -> Option<Duration> {
        self.hides_at
    }

    /// From 0 to 1.
    pub fn opacity(&self, now: Duration) -> f32 {
        let end = f32::from(u8::from(self.shows));
        let Some((began, start)) = self.since else {
            return end;
        };
        let takes = if self.shows { Self::IN } else { Self::OUT };
        let part = now.saturating_sub(began).as_secs_f32() / takes.as_secs_f32();
        start + (end - start) * part.min(1.)
    }

    pub fn is_changing(&self, now: Duration) -> bool {
        self.opacity(now) != f32::from(u8::from(self.shows))
    }

    fn stays(&self) -> bool {
        self.over || self.dragged
    }

    fn update(&mut self, shows: bool, now: Duration) {
        let shows = shows || self.stays();
        if shows != self.shows {
            self.since = Some((now, self.opacity(now)));
            self.shows = shows;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTENT: Extent = Extent {
        history: 100,
        rows: 20,
        line: 15.,
    };

    fn at_end() -> Scroll {
        let mut scroll = Scroll::default();
        scroll.follow(0, 0, EXTENT);
        scroll
    }

    #[test]
    fn steps_of_the_wheel_add_up_to_rows() {
        let mut scroll = at_end();
        let mut rows = |up| {
            scroll.by_wheel(up, false, EXTENT);
            scroll.row()
        };
        // 50 points are three rows and a third.
        assert_eq!([rows(1.), rows(1.), rows(1.)], [97, 93, 90]);
        assert_eq!(rows(-30.), 100);
    }

    #[test]
    fn output_moves_the_view_only_at_the_end() {
        let more = Extent {
            history: 110,
            ..EXTENT
        };
        let mut scroll = at_end();
        assert!(scroll.follow(more.history, 0, more));
        assert_eq!(scroll.row(), 110);
        scroll.by_rows(-5, more);
        assert!(!scroll.follow(more.history, 0, more));
        // A full history drops its first rows, and the text stays where it is.
        assert!(scroll.follow(more.history, 3, more));
        assert_eq!(scroll.row(), 102);
        scroll.by_rows(8, more);
        assert_eq!((scroll.row(), scroll.held), (110, false));
    }

    #[test]
    fn dragging_far_outside_scrolls_faster() {
        let speeds = [-90., -50., -1., 0., 300., 301., 325., 999.];
        let speeds = speeds.map(|y| speed_outside(y, EXTENT));
        assert_eq!(speeds, [-15, -15, -1, 0, 0, 1, 8, 15]);
    }

    #[test]
    fn the_slider_goes_with_the_text() {
        let mut scroll = at_end();
        let slider = Slider::of(&scroll, EXTENT).unwrap();
        assert_eq!((slider.top, slider.height), (250., 50.));
        scroll.to(slider.dragged(-125.), EXTENT);
        assert_eq!(scroll.row(), 50);
        scroll.to(slider.place_for(25.), EXTENT);
        assert_eq!(scroll.row(), 0);
        let all = Extent {
            history: 0,
            ..EXTENT
        };
        assert_eq!(Slider::of(&scroll, all), None);
    }

    #[test]
    fn the_scrollbar_fades_after_a_while() {
        let ms = Duration::from_millis;
        let mut reveal = Reveal::default();
        reveal.scrolled(ms(0));
        assert_eq!(reveal.opacity(ms(50)), 0.5);
        reveal.tick(reveal.wake_at().unwrap());
        assert_eq!(reveal.opacity(ms(900)), 0.5);
        assert!(!reveal.is_changing(ms(1300)));
        reveal.mouse(true, ms(2000));
        reveal.scrolled(ms(3000));
        assert_eq!((reveal.wake_at(), reveal.opacity(ms(9000))), (None, 1.));
    }
}
