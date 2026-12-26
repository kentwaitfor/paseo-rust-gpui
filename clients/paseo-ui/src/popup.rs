//! What pickers and menus have in common: they open from a button over everything, take the
//! keyboard, and give it back.

use gpui::prelude::*;
use gpui::{App, Div, FocusHandle, MouseButton, Pixels, Stateful, Subscription, Window, div, px};

use crate::color::Color;
use crate::floating::{Align, Side, Spot};
use crate::layout::Viewport;
use crate::names::{Name, Named};
use crate::overlay::Overlay;
use crate::theme::{Theme, radius};

/// Whether it is open, and who had the keyboard before.
pub(crate) struct Opening {
    focus: FocusHandle,
    before: Option<FocusHandle>,
    /// Only while it is open.
    overlay: Option<Overlay>,
    covered: Option<Subscription>,
}

impl Opening {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle(),
            before: None,
            overlay: None,
            covered: None,
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.overlay.is_some()
    }

    /// What has the keyboard while nothing inside has it.
    pub(crate) fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// False if it was open already.
    pub(crate) fn open(&mut self, window: &mut Window, cx: &mut App) -> bool {
        if self.is_open() {
            return false;
        }
        self.overlay = Some(Overlay::new(cx));
        self.before = window.focused(cx);
        self.focus.focus(window, cx);
        true
    }

    /// False if it was closed already.
    pub(crate) fn close(&mut self, window: &mut Window, cx: &mut App) -> bool {
        if self.overlay.take().is_none() {
            return false;
        }
        self.covered = None;
        let before = self.before.take();
        // Something else may have taken it by now.
        if self.focus.contains_focused(window, cx) {
            match before {
                Some(before) => before.focus(window, cx),
                None => window.blur(cx),
            }
        }
        true
    }

    /// What closes it when something else fills the window.
    pub(crate) fn closes_with(&mut self, covered: Subscription) {
        self.covered = Some(covered);
    }

    /// Nobody has the keyboard after it.
    pub(crate) fn give_back_to_nobody(&mut self) {
        self.before = None;
    }
}

/// On which side of its button a picker or a menu opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opens {
    /// Above it, and both begin at the left.
    Above,
    /// Above it, and both end at the right.
    AboveAtEnd,
    /// Below it, and both begin at the left.
    Below,
    /// Below it, and both end at the right.
    BelowAtEnd,
}

/// Paseo's phone app places its pickers in another way than its web page and its desktop app.
pub(crate) const IS_NATIVE: bool = cfg!(target_os = "ios");

impl Opens {
    /// Where a picker goes.
    pub(crate) fn spot(self) -> Spot {
        if IS_NATIVE {
            Self::Below.spot_everywhere()
        } else {
            self.spot_everywhere()
        }
    }

    /// Where a menu goes, which is not different in the phone app.
    pub(crate) const fn spot_everywhere(self) -> Spot {
        let (side, align) = match self {
            Self::Above => (Side::Top, Align::Start),
            Self::Below => (Side::Bottom, Align::Start),
            Self::BelowAtEnd => (Side::Bottom, Align::End),
            Self::AboveAtEnd => (Side::Top, Align::End),
        };
        Spot {
            side,
            align,
            distance: if IS_NATIVE { px(4.) } else { px(5.) },
            margin: px(16.),
            turns: IS_NATIVE,
            uncounted: px(0.),
        }
    }
}

/// Whether they come from the end of the window as a sheet.
pub(crate) fn is_compact(window: &Window) -> bool {
    let area = window.viewport_size();
    Viewport::new(area.width.into(), area.height.into()).is_compact()
}

/// Goes to what is next inside, and never leaves it.
pub fn focus_beside(inside: &FocusHandle, backwards: bool, window: &mut Window, cx: &mut App) {
    let start = window.focused(cx);
    let mut first = None;
    loop {
        if backwards {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        let here = window.focused(cx);
        if here != start && inside.contains_focused(window, cx) {
            return;
        }
        // Nothing else is there.
        if here == start || here == first {
            break;
        }
        first = first.or(here);
    }
    if let Some(start) = start {
        window.focus(&start, cx);
    }
}

/// Covers the rest of the window. A press on it does nothing else than what `close` does.
pub(crate) fn backdrop(
    name: Name,
    close: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .named(name)
        .size_full()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| close(window, cx))
}

/// The box around it.
pub(crate) fn frame(name: Name, background: Color, theme: &Theme) -> Stateful<Div> {
    let shadow = theme.shadows.md;
    div()
        .named(name)
        .occlude()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(radius::LG)
        .border_1()
        .border_color(theme.colors.border_accent)
        .bg(background)
        .shadow(vec![shadow.cast()])
}

/// The radius of what lies in a corner of the frame, inside its border.
pub(crate) const INNER_RADIUS: Pixels = px(7.);
