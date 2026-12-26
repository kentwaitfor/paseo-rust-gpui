//! The line over a message that says which agent wrote it. It goes there.

use gpui::prelude::*;
use gpui::{FontWeight, Pixels, Role, Window, div, px};
use paseo_protocol::AgentMessageSender;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, icon, radius};

use crate::known::Known;
use crate::names;

/// Before the icon, with the line around a button that nobody sees here.
const BEFORE: Pixels = px(13.);

/// It ends where the message does.
pub(crate) struct Line<'a> {
    /// Of the message.
    pub(crate) id: &'a str,
    pub(crate) sender: &'a AgentMessageSender,
    pub(crate) known: &'a Known,
}

impl Line<'_> {
    pub(crate) fn draw(
        &self,
        open: Press,
        sizing: Sizing,
        window: &Window,
        theme: &Theme,
    ) -> Control {
        let Self { id, sender, known } = self;
        let agent = known.agents.get(&sender.id);
        let title = agent.and_then(|agent| agent.title.as_ref());
        let label = title.or(sender.title.as_ref()).unwrap_or(&sender.id);
        let label = format!("Sent by {label}");
        let provider = agent.map_or("", |agent| &agent.provider);
        let size = theme.font_sizes.sm;
        let name = names::sender(id);
        let lit = theme.colors.foreground;
        let content = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(label.clone())
            .group(name.as_str().to_owned())
            .max_w_full()
            .min_h(match sizing {
                Sizing::Pointer => px(28.),
                Sizing::Touch => px(32.),
            })
            .pl(BEFORE)
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .active(|line| line.opacity(0.85))
            .child(
                Icon::of_provider(provider)
                    .draw(icon::MD, sizing)
                    .flex_none()
                    .text_color(theme.colors.foreground_muted)
                    .group_hover(name.as_str().to_owned(), move |icon| icon.text_color(lit)),
            )
            .child(
                div()
                    // Without an ID, GPUI does not color its letters under a mouse.
                    .id("label")
                    .min_w_0()
                    .truncate()
                    .text_size(size)
                    .line_height(line_height(size, window))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.colors.foreground_muted)
                    .group_hover(name.as_str().to_owned(), move |text| text.text_color(lit))
                    .child(label),
            );
        Control::new(name, content, Ring::Around(radius::FULL)).on_click(open)
    }
}
