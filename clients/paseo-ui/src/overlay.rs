//! Whether something is open over the window: a menu, a picker, a dialog, a sheet or a question.
//!
//! While it is, the keys are for it, and not for what lies below.

use std::rc::Rc;

use gpui::{App, Context, Global, Subscription};

pub use crate::popup::focus_beside;

/// Each [`Overlay`] has a share of it.
#[derive(Default)]
struct Shares(Rc<()>);

impl Global for Shares {}

/// Whatever is open keeps it until it closes.
pub struct Overlay {
    _share: Rc<()>,
}

impl Overlay {
    pub fn new(cx: &mut App) -> Self {
        Self {
            _share: cx.default_global::<Shares>().0.clone(),
        }
    }
}

/// Tells whenever something opens. The mouse does not move then, so what is below can't tell that it
/// left.
pub fn on_open<V: 'static>(
    cx: &mut Context<V>,
    mut hear: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<Shares>(move |view, cx| {
        if is_open(cx) {
            hear(view, cx);
        }
    })
}

/// Something else fills the window now, such as the settings.
pub(crate) struct Covered;

impl Global for Covered {}

/// Closes the menus and the pickers that are open, so that they are not there again afterwards.
pub(crate) fn cover(cx: &mut App) {
    cx.set_global(Covered);
}

/// Ask it before a key that works everywhere does something below, such as the one for searching.
pub fn is_open(cx: &App) -> bool {
    cx.try_global::<Shares>()
        .is_some_and(|shares| Rc::strong_count(&shares.0) > 1)
}
