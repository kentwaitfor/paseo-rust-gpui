//! A button of the row.

use gpui::prelude::*;
use gpui::{AnyElement, App, Role, SharedString, Window, div, px};
use paseo_composer::controls::{Highlight, ModeSign};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::sizes::Sizes;

/// The same in every theme.
pub(super) const fn highlighted(highlight: Highlight) -> Color {
    match highlight {
        Highlight::Blue => Color::hex(0x60a5fa),
        Highlight::Green => Color::hex(0x4ade80),
        Highlight::Purple => Color::hex(0xa855f7),
        Highlight::Yellow => Color::hex(0xfbbf24),
    }
}

/// What stands for a mode.
pub const fn mode_icon(sign: ModeSign) -> Icon {
    match sign {
        ModeSign::Robot => Icon::Bot,
        ModeSign::Shield => Icon::Shield,
        ModeSign::Alert => Icon::ShieldAlert,
        ModeSign::Check => Icon::ShieldCheck,
        ModeSign::Dots => Icon::ShieldEllipsis,
        ModeSign::Off => Icon::ShieldOff,
        ModeSign::Plus => Icon::ShieldPlus,
        ModeSign::Question => Icon::ShieldQuestionMark,
    }
}

/// What stands for an option, by the name of its icon.
pub fn option_icon(name: Option<&str>) -> Icon {
    match name {
        Some("list-todo") => Icon::ListTodo,
        Some("shield-check") => Icon::ShieldCheck,
        Some("zap") => Icon::Zap,
        _ => Icon::Sliders,
    }
}

/// One button of the row.
pub(super) struct Button {
    pub(super) name: Name,
    /// For a screen reader.
    pub(super) label: SharedString,
    pub(super) tooltip: Option<Tooltip>,
    pub(super) icon: Option<Icon>,
    pub(super) highlight: Option<Highlight>,
    /// Without one, only the icon shows.
    pub(super) text: Option<SharedString>,
    /// Paler, behind the text.
    pub(super) more: Option<SharedString>,
    pub(super) has_arrow: bool,
    /// What it opens is there.
    pub(super) is_open: bool,
    /// What it opens. It finds its place by the button.
    pub(super) opens: Option<AnyElement>,
}

/// Its tooltip comes at once.
pub(crate) fn tooltip(label: impl Into<SharedString>) -> Tooltip {
    Tooltip::new(label, Side::Top).at_once()
}

impl Button {
    pub(super) fn draw(
        self,
        is_disabled: bool,
        sizes: Sizes,
        window: &Window,
        cx: &App,
    ) -> Control {
        let theme = cx.theme();
        let colors = &theme.colors;
        let over = colors.surface2;
        let has_text = self.text.is_some();
        // An icon that is alone is darker for a finger, as the other buttons are.
        let usual = match sizes.sizing {
            Sizing::Touch if !has_text => colors.foreground,
            _ => colors.foreground_muted,
        };
        let shade = self.highlight.map_or(usual, highlighted);
        let size = theme.font_sizes.base;
        let line = |text: SharedString| {
            let line = div().text_size(size).line_height(line_height(size, window));
            line.child(text)
        };
        let icon = self.icon.map(|icon| {
            let icon = icon.draw(sizes.glyph, sizes.sizing);
            icon.text_color(shade)
        });
        let text = self.text.map(|text| {
            let text = line(text).text_color(colors.foreground_muted);
            text.min_w_0().truncate()
        });
        let more = self.more.map(|more| {
            let more = line(more).text_color(colors.foreground_extra_muted);
            more.flex_none().whitespace_nowrap()
        });
        let arrow = self.has_arrow.then(|| {
            let arrow = Icon::ChevronDown.draw(icon::SM, Sizing::Pointer);
            arrow
                .text_color(colors.foreground_muted)
                .relative()
                .top(px(1.))
        });
        let button = div()
            .named(self.name.clone())
            .role(Role::Button)
            .aria_label(self.label)
            .h(sizes.disc)
            .rounded(radius::FULL)
            .flex()
            .items_center()
            .when(self.is_open, |button| button.bg(over))
            .hover(move |style| style.bg(over))
            .active(move |style| style.bg(over))
            .map(|button| match has_text {
                true => button.min_w_0().px_2().gap_1(),
                false => button.flex_none().w(sizes.disc).justify_center(),
            })
            .children(icon)
            .children(text)
            .children(more)
            .children(arrow)
            .children(self.opens);
        let ring = Ring::Around(radius::FULL);
        let control = Control::new(self.name, button, ring).disabled(is_disabled);
        match self.tooltip {
            Some(tooltip) => control.tooltip(tooltip),
            None => control,
        }
    }
}
