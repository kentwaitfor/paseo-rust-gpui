//! What goes on in one part of the window, for as long as it does. It looks like a message.

use gpui::prelude::*;
use gpui::{App, Context, Entity, Subscription, Window, div, px};

use super::{Place, Stay, Toast, Toasts, dismiss_in};

/// Put it into a part that is [`relative`](gpui::Styled::relative). It lies over that part, and lets
/// a message of [`show`](super::show) go before it, because both are in the same place.
pub struct Notice {
    own: Entity<Toasts>,
    others: Entity<Toasts>,
    is_there: Option<super::Id>,
    _others: Subscription,
}

impl Notice {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let others = Toasts::of_app(cx);
        Self {
            own: cx.new(|cx| Toasts::new(Place::App, cx)),
            _others: cx.observe(&others, |_, _, cx| cx.notify()),
            others,
            is_there: None,
        }
    }

    /// `None` when nothing goes on any more.
    pub fn say(&mut self, what: Option<Toast>, cx: &mut Context<Self>) {
        let Some(toast) = what else {
            if let Some(id) = self.is_there.take() {
                dismiss_in(&self.own, id, cx);
            }
            return;
        };
        let is_same = self.own.read(cx).current.as_ref().is_some_and(|shown| {
            Some(shown.id) == self.is_there
                && shown.toast.name == toast.name
                && shown.toast.text == toast.text
        });
        if !is_same {
            let (id, _) = (self.own).update(cx, |own, cx| own.show(toast.stays_on(), cx));
            self.is_there = Some(id);
        }
    }

    /// Whether a message has the place, and whether it goes right now.
    fn waits(&self, cx: &App) -> Option<bool> {
        let current = self.others.read(cx).current.as_ref();
        current.map(|shown| matches!(shown.stay, Stay::Leaving))
    }
}

impl Render for Notice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let waits = self.waits(cx);
        if waits == Some(true) {
            window.request_animation_frame();
        }
        div()
            .absolute()
            .top(px(12.))
            .left(px(16.))
            .right(px(16.))
            .children(waits.is_none().then(|| self.own.clone()))
    }
}
