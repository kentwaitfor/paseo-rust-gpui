//! Choosing the theme with a shortcut, and from the command center.

use std::rc::Rc;

use gpui::{App, Global, Window};
use paseo_settings::ThemeChoice;

type Choose = dyn Fn(ThemeChoice, &Window, &mut App);

/// Set this whenever the user chooses another theme. Without it, there is none to choose.
#[derive(Clone)]
pub struct Themes {
    chosen: ThemeChoice,
    choose: Rc<Choose>,
}

impl Global for Themes {}

impl Themes {
    pub fn new(
        chosen: ThemeChoice,
        choose: impl Fn(ThemeChoice, &Window, &mut App) + 'static,
    ) -> Self {
        let choose = Rc::new(choose);
        Self { chosen, choose }
    }

    pub fn set(self, cx: &mut App) {
        cx.set_global(self);
    }

    pub(crate) const fn chosen(&self) -> ThemeChoice {
        self.chosen
    }

    pub(crate) fn of(cx: &App) -> Option<&Self> {
        cx.try_global()
    }

    /// It is kept, and the app looks like it at once.
    pub(crate) fn choose(theme: ThemeChoice, window: &Window, cx: &mut App) {
        if let Some(own) = Self::of(cx).cloned() {
            (own.choose)(theme, window, cx);
        }
    }
}
