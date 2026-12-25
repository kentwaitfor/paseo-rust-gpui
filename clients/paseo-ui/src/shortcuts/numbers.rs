//! Whether the workspaces show their numbers: while the key is held that goes to them.

use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, Global, Modifiers, Subscription, Task};
use paseo_shortcuts::Modifier;

use super::{ShortcutStore, platform};

/// Somebody who only presses a shortcut never sees them.
pub const NUMBERS_DELAY: Duration = Duration::from_millis(150);

pub struct Numbers {
    /// As they were last told.
    held: Modifiers,
    /// The numbers are to see, or soon will be.
    shown: Option<Shown>,
    _follow: Subscription,
}

enum Shown {
    Soon(#[expect(dead_code, reason = "it ends with this")] Task<()>),
    Now,
}

struct Own(Entity<Numbers>);

impl Global for Own {}

/// It needs the store.
pub(super) fn init(cx: &mut App) {
    let shortcuts = ShortcutStore::of(cx).shortcuts().clone();
    let numbers = cx.new(|cx: &mut Context<Numbers>| Numbers {
        held: Modifiers::none(),
        shown: None,
        // Another key may count now.
        _follow: cx.observe(&shortcuts, |numbers, _, cx| numbers.hide(cx)),
    });
    cx.set_global(Own(numbers));
}

impl Numbers {
    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Own>().0.clone()
    }

    pub const fn are_shown(&self) -> bool {
        matches!(self.shown, Some(Shown::Now))
    }

    /// Until the key is pressed again.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if self.shown.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn hold(&mut self, now: Modifiers, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.held, now);
        let shortcuts = ShortcutStore::of(cx).shortcuts().clone();
        let own = shortcuts.read(cx).held_for_numbers(platform(cx));
        let is_held = |held: Modifiers| own.is_some_and(|own| holds(held, own));
        if !is_held(now) || now.shift && !before.shift {
            self.hide(cx);
        } else if !is_held(before) && !now.shift {
            let timer = cx.background_executor().timer(NUMBERS_DELAY);
            self.shown = Some(Shown::Soon(cx.spawn(async move |numbers, cx| {
                timer.await;
                let _ = numbers.update(cx, |numbers: &mut Self, cx| {
                    numbers.shown = Some(Shown::Now);
                    cx.notify();
                });
            })));
        }
    }

    /// The window hears no keys any more.
    pub(super) fn forget(&mut self, cx: &mut Context<Self>) {
        self.held = Modifiers::none();
        self.hide(cx);
    }
}

pub const fn holds(held: Modifiers, modifier: Modifier) -> bool {
    match modifier {
        Modifier::Alt => held.alt,
        Modifier::Meta => held.platform,
        Modifier::Control => held.control,
    }
}
