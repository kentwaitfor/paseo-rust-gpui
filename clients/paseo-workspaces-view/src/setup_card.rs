//! The card at the end of the sidebar, for a project whose new worktrees don't prepare themselves.

use gpui::prelude::*;
use gpui::{Context, EventEmitter, FontWeight, Role, Window, div, px};
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::{line_height, lines};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, radius};
use paseo_workspaces::SetupPlace;

use crate::names;

const TITLE: &str = "Set up worktree scripts";
const TEXT: &str = "Add setup commands so new worktrees can install dependencies and prepare \
                    themselves automatically.";
const OPEN: &str = "Open project settings";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupCardEvent {
    /// The user does not want to see it again.
    Closed(SetupPlace),
    OpenSettings(SetupPlace),
}

pub struct SetupCard {
    place: SetupPlace,
}

impl EventEmitter<SetupCardEvent> for SetupCard {}

impl SetupCard {
    pub const fn new(place: SetupPlace) -> Self {
        Self { place }
    }

    fn draw_close(&self, cx: &Context<Self>) -> Control {
        let colors = &cx.theme().colors;
        let foreground = colors.foreground;
        let name = names::close_setup_card(&self.place.project);
        let cross = Icon::X.draw(px(14.), Sizing::Pointer);
        let cross = cross.text_color(colors.foreground_muted);
        let cross = cross.group_hover(name.as_str().to_owned(), move |cross| {
            cross.text_color(foreground)
        });
        let button = div()
            .named(name.clone())
            .group(name.as_str().to_owned())
            .role(Role::Button)
            .aria_label("Dismiss")
            .flex_none()
            .size(px(14.))
            .child(cross)
            .on_click(cx.listener(|card, _, _, cx| {
                cx.emit(SetupCardEvent::Closed(card.place.clone()));
            }));
        Control::new(name, button, Ring::Around(radius::SM))
    }

    fn draw_open(&self, window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let name = names::open_setup(&self.place.project);
        let button = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(OPEN)
            .flex_1()
            .min_w_0()
            .py_2()
            .px_3()
            .rounded(radius::MD)
            .border_1()
            .border_color(theme.colors.foreground)
            .bg(theme.colors.foreground)
            .active(|button| button.opacity(0.8))
            .flex()
            .justify_center()
            .text_size(theme.font_sizes.sm)
            .line_height(lines(window).1)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.colors.surface0)
            .child(div().min_w_0().truncate().child(OPEN))
            .on_click(cx.listener(|card, _, _, cx| {
                cx.emit(SetupCardEvent::OpenSettings(card.place.clone()));
            }));
        Control::new(name, button, Ring::Around(radius::MD))
    }
}

impl Render for SetupCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let title = div()
            .flex_1()
            .min_w_0()
            .line_clamp(2)
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(theme.colors.foreground)
            .child(TITLE);
        let text = div()
            .text_size(theme.font_sizes.sm)
            .line_height(lines(window).1)
            .text_color(theme.colors.foreground_muted)
            .child(TEXT);
        div()
            .named(names::setup_card(&self.place.project))
            .role(Role::Alert)
            .aria_label(TITLE)
            .w_full()
            .py_3()
            .px_4()
            .border_t_1()
            .border_color(theme.colors.border)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(title)
                    .child(self.draw_close(cx)),
            )
            .child(text)
            .child(div().mt_2().flex().child(self.draw_open(window, cx)))
    }
}
