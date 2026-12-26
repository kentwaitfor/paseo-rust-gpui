//! Shows the sessions of one provider only.

use gpui::prelude::*;
use gpui::{Context, Entity, FontWeight, Role, SharedString, Window, div, px};
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::picker::{Choice, Opens, Picker, PickerEvent};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_workspaces::importing::Page;

use super::ImportSession;
use crate::names;

fn icon_of(provider: Option<&str>) -> Icon {
    provider.map_or(Icon::Layers, Icon::of_provider)
}

impl ImportSession {
    pub(super) fn new_filter(cx: &mut Context<Self>) -> Entity<Picker<Option<String>>> {
        let title = "Filter by provider";
        cx.new(|cx| Picker::new(names::IMPORTING_FILTERS, title, Opens::Below, cx))
    }

    pub(super) fn hear_filter(
        &mut self,
        _: &Entity<Picker<Option<String>>>,
        event: &PickerEvent<Option<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let PickerEvent::Picked(provider) = event {
            self.importing.choose_provider(provider.clone());
            self.changed(window, cx);
        }
    }

    pub(super) fn show_filter(&self, page: &Page, cx: &mut Context<Self>) {
        let all = Choice::new(None, "All").quiet_icon(Icon::Layers);
        let own = page.choices.iter().map(|choice| {
            let icon = icon_of(Some(&choice.provider));
            Choice::new(Some(choice.provider.clone()), choice.label.clone()).quiet_icon(icon)
        });
        let choices = std::iter::once(all).chain(own).collect();
        let chosen = self.importing.provider().map(str::to_owned);
        self.filter
            .update(cx, |filter, cx| filter.show(choices, Some(chosen), cx));
    }

    /// `None` if there is nothing to choose from.
    pub(super) fn draw_filter(
        &self,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if self.page.choices.len() < 2 {
            return None;
        }
        let theme = cx.theme();
        let colors = &theme.colors;
        let (over, pressed) = (colors.surface2, colors.surface3);
        let filter = self.filter.clone();
        let label = filter.read(cx).chosen().map(|choice| choice.label.clone());
        let label = label.unwrap_or_else(|| SharedString::from("All"));
        let small = |icon: Icon| {
            let icon = icon.draw(icon::SM, sizing).flex_none();
            icon.text_color(colors.foreground_muted)
        };
        let button = div()
            .named(names::IMPORTING_FILTER)
            .role(Role::Button)
            .aria_label(format!("Filter: {label}"))
            .max_w_full()
            .px_3()
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(radius::MD)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface1)
            .hover(move |button| button.bg(over))
            .active(move |button| button.bg(pressed))
            .child(small(icon_of(self.importing.provider())))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(theme.font_sizes.base)
                    .line_height(lines(window).0)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.foreground)
                    .child(label),
            )
            .child(small(Icon::ChevronDown));
        let own = filter.clone();
        let button = Control::new(names::IMPORTING_FILTER, button, Ring::Around(radius::MD))
            .on_click(Box::new(move |_, window, cx| {
                own.update(cx, |filter, cx| filter.toggle(window, cx));
            }));
        // The list is as wide as the sheet.
        Some(div().relative().pb_2().flex().child(button).child(filter))
    }
}
