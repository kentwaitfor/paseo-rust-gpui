//! The usage among the settings of a host.

use gpui::prelude::*;
use gpui::{Context, Entity, Subscription, Window, div};
use paseo_ui::button::Place;
use paseo_ui::card::{Beside, section_with};
use paseo_ui::names::Named;
use paseo_ui::pointer::sizing;
use paseo_ui::theme::ActiveTheme;

use crate::known::Usage;
use crate::names;
use crate::surface::{Surface, Whose};

pub struct UsagePage {
    surface: Entity<Surface>,
    _follow: Subscription,
}

impl UsagePage {
    pub fn new(usage: Entity<Usage>, host: Option<String>, cx: &mut Context<Self>) -> Self {
        let surface = cx.new(|cx| Surface::new(usage, Whose::Fixed(host), cx));
        Self {
            _follow: cx.observe(&surface, |_, _, cx| cx.notify()),
            surface,
        }
    }

    /// Shows the usage of another host.
    pub fn show(&mut self, host: Option<String>, cx: &mut Context<Self>) {
        self.surface
            .update(cx, |surface, cx| surface.show(host, cx));
    }
}

impl Render for UsagePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizing = sizing(window, cx);
        let (controls, body) = self.surface.update(cx, |surface, cx| {
            let controls = surface.controls(Place::Block, sizing, cx);
            (controls, surface.body(sizing, window, cx))
        });
        let end = (!controls.is_empty()).then(|| {
            let row = div().flex().items_center().gap_2().children(controls);
            row.into_any_element()
        });
        let beside = Beside {
            end,
            ..Beside::default()
        };
        section_with("Plan usage", beside, body, cx.theme(), window).named(names::SECTION)
    }
}
