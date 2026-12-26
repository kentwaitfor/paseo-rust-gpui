//! The usage over what is open.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, EventEmitter, Pixels, SharedString, Subscription, Window, div, px,
};
use paseo_ui::button::Place;
use paseo_ui::control::Control;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::sheet::{Done, Filling, subtitle};

use crate::known::Usage;
use crate::names;
use crate::surface::{Surface, Whose};

/// Of the host that the user chose, or of the one that is open.
pub struct UsageDialog {
    surface: Entity<Surface>,
    _follow: Subscription,
}

impl EventEmitter<Done> for UsageDialog {}

impl UsageDialog {
    pub fn new(usage: Entity<Usage>, cx: &mut Context<Self>) -> Self {
        let surface = cx.new(|cx| Surface::new(usage, Whose::Chosen, cx));
        Self {
            _follow: cx.observe(&surface, |_, _, cx| cx.notify()),
            surface,
        }
    }
}

impl Filling for UsageDialog {
    const WIDTH: Pixels = px(640.);

    fn title(&self) -> SharedString {
        "Usage".into()
    }

    /// The host, if there are several.
    fn subtitle(&self, _: Sizing, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let surface = self.surface.read(cx);
        let host = surface.host(cx).filter(|_| surface.has_choice(cx))?;
        Some(subtitle(surface.label(&host, cx), window, cx))
    }

    fn has_footer(&self) -> bool {
        false
    }

    fn header_actions(
        &mut self,
        sizing: Sizing,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Control> {
        self.surface
            .update(cx, |surface, cx| surface.controls(Place::Sheet, sizing, cx))
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let body = self
            .surface
            .update(cx, |surface, cx| surface.body(sizing, window, cx));
        div().named(names::DIALOG_BODY).child(body)
    }
}
