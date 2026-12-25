//! What the sidebar shows.
//!
//! The port has no plugins yet. In Paseo they bring more views, and more rows that can also be put
//! into another order.

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, px};
use paseo_ui::card::{Beside, Room, row, rows, section, section_with};
use paseo_ui::control::Press;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::switch::switch;
use paseo_ui::theme::{ActiveTheme, icon};

use crate::choices::Choices;
use crate::names;
use crate::select::{Question, Select};

const FOOTER: &str = "Choose which rows appear at the bottom of the sidebar and in what order. Add project and the icon row always show";

pub(crate) struct Sidebar {
    choices: Entity<Choices>,
    view: Entity<Select>,
    is_compact: bool,
    sizing: Sizing,
}

impl Sidebar {
    pub(crate) fn new(choices: Entity<Choices>, cx: &mut Context<Self>) -> Self {
        cx.observe(&choices, |_, _, cx| cx.notify()).detach();
        let view = cx.new(|cx| Select::new(Question::SidebarView, choices.clone(), cx));
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        Self {
            choices,
            view,
            is_compact: false,
            sizing: Sizing::Pointer,
        }
    }

    /// Call it before each time it is drawn.
    pub(crate) const fn fit(&mut self, is_compact: bool, sizing: Sizing) {
        self.is_compact = is_compact;
        self.sizing = sizing;
    }

    fn footer(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_on = self
            .choices
            .read(cx)
            .settings()
            .sidebar_footer
            .shows_usage();
        let press: Press = Box::new(cx.listener(move |this, _, _, cx| {
            this.choices.update(cx, |choices, cx| {
                choices.change(|settings| settings.sidebar_footer.show_usage(!is_on), cx);
            });
        }));
        let switch = switch(
            names::SHOW_USAGE,
            "Usage",
            is_on,
            Some(press),
            self.sizing,
            window,
            cx,
        );
        let theme = cx.theme();
        let glyph = Icon::CircleGauge
            .draw(icon::MD, self.sizing)
            .text_color(theme.colors.foreground_muted);
        let control = (switch.into_any_element(), Room::Own);
        let usage = row(("Usage".into(), None), control, self.sizing, theme, window)
            .pl(px(16.) + icon::MD + px(12.))
            .relative()
            .child(
                div()
                    .absolute()
                    .left_4()
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(glyph),
            )
            .named(names::USAGE_ROW);
        let beside = Beside {
            info: Some((names::SIDEBAR_FOOTER_INFO, FOOTER)),
            ..Beside::default()
        };
        section_with("Footer", beside, rows([usage], theme), theme, window)
            .named(names::SIDEBAR_FOOTER)
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizing = self.sizing;
        let view = self
            .view
            .update(cx, |select, cx| select.row(sizing, window, cx));
        let theme = cx.theme();
        let view = section("Sidebar view", rows([view], theme), theme, window);
        // The sidebar of a phone has only what plugins bring to these rows.
        let footer = (!self.is_compact).then(|| self.footer(window, cx));
        div().child(view).children(footer)
    }
}
