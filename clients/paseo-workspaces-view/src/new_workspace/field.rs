//! A field of the page. It opens a list of what can be in it.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, HighlightStyle, Pixels, Role, SharedString, StyledText, Window, div, px,
};
use paseo_ui::control::{Control, Ring, Tooltip};
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::{ActiveTheme, icon, radius};

/// In a narrow window.
pub(crate) const HEIGHT: Pixels = px(56.);
/// Of a field in a row.
const MOST: Pixels = px(240.);
const PALE: f32 = 0.6;

/// How high the row of them is, where there is room for one.
pub(crate) fn row_height(window: &Window, cx: &App) -> Pixels {
    match sizing(window, cx) {
        Sizing::Pointer => px(28.),
        Sizing::Touch => px(32.),
    }
}

pub(crate) struct Field {
    pub(crate) name: Name,
    /// Only a narrow window shows it.
    pub(crate) label: &'static str,
    /// What a screen reader says in place of the label.
    pub(crate) spoken: Option<&'static str>,
    pub(crate) hint: Tooltip,
    pub(crate) icon: AnyElement,
    /// A word before the value, for where the label can't be seen.
    pub(crate) before: Option<&'static str>,
    pub(crate) value: SharedString,
    /// What tells more of it.
    pub(crate) after: Option<SharedString>,
    pub(crate) is_disabled: bool,
}

impl Field {
    /// `group` is for an icon that changes together with it.
    pub(crate) fn draw(
        self,
        group: SharedString,
        is_compact: bool,
        window: &Window,
        cx: &App,
    ) -> Control {
        let theme = cx.theme();
        let (colors, is_disabled) = (&theme.colors, self.is_disabled);
        let (line, small_line) = lines(window);
        let chevron = Icon::ChevronDown
            .draw(icon::SM, Sizing::Pointer)
            .flex_none()
            .relative()
            .top(px(1.))
            .text_color(colors.foreground_extra_muted);
        let place = div().size(icon::MD).flex_none().flex().items_center();
        let place = place.justify_center().child(self.icon);
        let before = self.before.filter(|_| !is_compact);
        let pale = HighlightStyle::color(colors.foreground_extra_muted.into());
        let mut text = String::new();
        let mut highlights = vec![];
        if let Some(before) = before {
            text = format!("{before} ");
            highlights.push((0..before.len(), pale));
        }
        text.push_str(&self.value);
        if let Some(after) = &self.after {
            let start = text.len();
            text = format!("{text} {after}");
            highlights.push((start..text.len(), pale));
        }
        let text = StyledText::new(text).with_highlights(highlights);
        let value = div()
            .min_w_0()
            .truncate()
            .text_size(theme.font_sizes.base)
            .line_height(line)
            .child(text);
        let field = div()
            .named(self.name.clone())
            .role(Role::Button)
            .aria_label(self.spoken.unwrap_or(self.label))
            .group(group)
            .min_w_0()
            .flex()
            .items_center()
            .when(is_disabled, |field| field.opacity(PALE));
        let (highlight, plain) = (colors.surface2, colors.surface0);
        if is_compact {
            let label = div()
                .truncate()
                .text_size(theme.font_sizes.sm)
                .line_height(small_line)
                .text_color(colors.foreground_muted)
                .child(self.label);
            let value = value.text_color(colors.foreground);
            let row = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(place)
                .child(value);
            let body = div().flex_1().min_w_0().flex().flex_col().gap(px(2.));
            let field = field
                .w_full()
                .h(HEIGHT)
                .flex_none()
                .px_3()
                .gap_2()
                .rounded(radius::XL)
                .bg(colors.surface1)
                .when(!is_disabled, |field| {
                    field
                        .hover(move |field| field.bg(highlight))
                        .active(move |field| field.bg(highlight))
                })
                .child(body.child(label).child(row))
                .child(chevron);
            return Control::new(self.name, field, Ring::Around(radius::XL)).inert(is_disabled);
        }
        let field = field
            .h(row_height(window, cx))
            .max_w(MOST)
            .px_2()
            .gap_1()
            .rounded(radius::XL2)
            .when(!is_disabled, |field| {
                field
                    .hover(move |field| field.bg(highlight))
                    .active(move |field| field.bg(plain))
            })
            .child(place)
            .child(value.text_color(colors.foreground_muted))
            .child(chevron);
        Control::new(self.name, field, Ring::Around(radius::XL2))
            .inert(is_disabled)
            .tooltip(self.hint)
    }
}
