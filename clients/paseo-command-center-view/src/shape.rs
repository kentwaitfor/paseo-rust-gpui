//! How the command center lies in the window, and where its list is scrolled to.

use std::ops::Range;

use gpui::{App, Pixels, ScrollHandle, Window, point, px};
use paseo_command_center::{Direction, Metrics};
use paseo_ui::button::FLOATING;
use paseo_ui::layout::{Sizing, Viewport};
use paseo_ui::theme::ActiveTheme;

/// Below the field, and between it and the list.
pub(crate) const GAP: Pixels = px(12.);
/// Of the bar with the tabs on a phone.
pub(crate) const BAR: Pixels = px(56.);
/// A keyboard for the screen is higher. What is lower is only the bar of one that is plugged in.
const LEAST_KEYBOARD: Pixels = px(120.);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shape {
    pub(crate) metrics: Metrics,
    pub(crate) sizing: Sizing,
    /// `None` for the panel in the middle.
    pub(crate) full: Option<Full>,
}

/// It fills the screen of a phone. The field is at the bottom, and the list goes up from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Full {
    /// Of the system's bar on top.
    pub(crate) top: Pixels,
    /// Of what the system has below.
    pub(crate) bottom: Pixels,
    /// Of the list, also where the field is over it.
    pub(crate) height: Pixels,
    /// How far the keyboard lifts the list and the field.
    pub(crate) lift: Pixels,
}

impl Shape {
    pub(crate) fn of(window: &Window, fills_phones: bool, cx: &App) -> Self {
        let area = window.viewport_size();
        let viewport = Viewport::new(area.width.into(), area.height.into());
        let is_compact = viewport.is_compact();
        let insets = window.insets();
        let (safe, keyboard) = (insets.safe_area, insets.ime.bottom);
        let full = (is_compact && fills_phones).then(|| Full {
            top: safe.top,
            bottom: safe.bottom,
            height: (area.height - safe.top - BAR).max(px(0.)),
            lift: match keyboard < LEAST_KEYBOARD {
                true => px(0.),
                false => (keyboard - safe.bottom).max(px(0.)),
            },
        });
        Self {
            metrics: Metrics::new(cx.theme().font_sizes.base.into(), is_compact),
            sizing: match is_compact {
                true => Sizing::Touch,
                false => Sizing::Pointer,
            },
            full,
        }
    }

    pub(crate) const fn direction(&self) -> Direction {
        match self.full {
            Some(_) => Direction::Up,
            None => Direction::Down,
        }
    }

    /// Of a small button.
    pub(crate) const fn small_button(&self) -> Pixels {
        small_button(self.sizing)
    }
}

pub(crate) const fn small_button(sizing: Sizing) -> Pixels {
    match sizing {
        Sizing::Pointer => px(28.),
        Sizing::Touch => px(32.),
    }
}

impl Full {
    /// What the field and the gaps around it take of the list.
    pub(crate) fn clearance(&self) -> Pixels {
        self.bottom + GAP + FLOATING + GAP
    }
}

/// Where the list is. It is counted from the field on, but GPUI always counts from the top.
#[derive(Debug, Default)]
pub(crate) struct Scroll {
    pub(crate) handle: ScrollHandle,
    /// The highest that GPUI can count to, as the list was when it was scrolled to.
    end: Option<Pixels>,
}

impl Scroll {
    /// How much of the list one has scrolled over.
    pub(crate) fn get(&self) -> Pixels {
        let offset = self.handle.offset().y;
        self.end.map_or(-offset, |end| end + offset)
    }

    /// `end` is `None` for a list that goes down.
    pub(crate) fn set(&mut self, to: Pixels, end: Option<Pixels>) {
        self.end = end;
        let offset = match end {
            Some(end) => (to - end).min(px(0.)),
            None => -to,
        };
        self.handle.set_offset(point(px(0.), offset));
    }

    /// Which part of the list is in a place that is so high.
    pub(crate) fn seen(&self, height: Pixels, clearance: Pixels) -> Range<Pixels> {
        let start = self.get() - clearance;
        start..start + height
    }
}
