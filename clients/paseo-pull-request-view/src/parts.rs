//! What several parts of the panel are made of.

use gpui::prelude::*;
use gpui::{App, Div, FontWeight, MouseButton, Pixels, Role, SharedString, Svg, Window, div, px};
use paseo_pull_request::Kind;
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::spinner_of;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_ui::tight::tight;

/// What all parts need to know to draw themselves.
pub(crate) struct Look<'a> {
    pub(crate) theme: &'a Theme,
    pub(crate) sizing: Sizing,
    /// The heights of a line of the base size and of the small one.
    lines: (Pixels, Pixels),
}

impl<'a> Look<'a> {
    pub(crate) fn of(window: &Window, cx: &'a App) -> Self {
        let theme = cx.theme();
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        Self {
            theme,
            sizing: sizing(window, cx),
            lines: (line_height(base, window), line_height(small, window)),
        }
    }

    /// One line, which gets shorter where there is less room.
    pub(crate) fn base(&self, text: impl Into<SharedString>) -> Div {
        div()
            .min_w_0()
            .flex()
            .text_size(self.theme.font_sizes.base)
            .line_height(self.lines.0)
            .text_color(self.theme.colors.foreground)
            .child(tight(text).shortens())
    }

    /// As [`Self::base`], small and in the color of what is less important.
    pub(crate) fn small(&self, text: impl Into<SharedString>) -> Div {
        self.base(text)
            .text_size(self.theme.font_sizes.sm)
            .line_height(self.lines.1)
            .text_color(self.theme.colors.foreground_muted)
    }

    pub(crate) fn icon(&self, icon: Icon, size: Pixels, color: Color) -> Svg {
        icon.draw(size, self.sizing).text_color(color)
    }

    pub(crate) fn muted_icon(&self, icon: Icon, size: Pixels) -> Svg {
        self.icon(icon, size, self.theme.colors.foreground_muted)
    }

    /// The arrow of what can be folded.
    pub(crate) fn arrow(&self, is_open: bool, size: Pixels) -> Svg {
        let arrow = match is_open {
            true => Icon::ChevronDown,
            false => Icon::ChevronRight,
        };
        self.muted_icon(arrow, size)
    }

    pub(crate) fn kind_icon(&self, kind: Kind, size: Pixels) -> Svg {
        let icon = match kind {
            Kind::Success => Icon::CircleCheck,
            Kind::Failure | Kind::Warning => Icon::CircleX,
            Kind::ActionRequired | Kind::Manual => Icon::Manual,
            Kind::Pending => Icon::CircleDot,
            Kind::Ignored => Icon::CircleSlash,
        };
        self.icon(icon, size, self.color(kind))
    }

    pub(crate) fn color(&self, kind: Kind) -> Color {
        let colors = &self.theme.colors;
        match kind {
            Kind::Success => colors.signals.status_success,
            Kind::Failure => colors.signals.status_danger,
            Kind::ActionRequired | Kind::Warning | Kind::Pending => colors.signals.status_warning,
            Kind::Manual | Kind::Ignored => colors.foreground_muted,
        }
    }

    /// A small count beside its icon.
    pub(crate) fn count(&self, icon: Svg, count: usize, color: Color) -> Div {
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(3.))
            .child(icon)
            .child(self.small(count.to_string()).text_color(color))
    }

    /// The row of a section that opens and closes it, with what is at its end.
    pub(crate) fn section(
        &self,
        (name, title): (Name, &'static str),
        is_open: bool,
        summary: impl IntoIterator<Item = Div>,
    ) -> Control {
        let row = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(title)
            .aria_expanded(is_open)
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .child(self.arrow(is_open, icon::SM))
            .child(self.small(title).font_weight(FontWeight::MEDIUM))
            .child(at_end().children(summary));
        Control::new(name, row, Ring::Missing)
    }

    /// What a section says in place of its content.
    pub(crate) fn says(&self, name: Name, text: &'static str) -> impl IntoElement + use<> {
        let line = self.small(text).px_3().py_2();
        line.named(name).role(Role::Label).aria_label(text)
    }

    /// A small text beside an icon that can be pressed, without a frame.
    pub(crate) fn button(
        &self,
        (name, label): (Name, &'static str),
        icon: Icon,
        is_busy: bool,
    ) -> Control {
        let colors = &self.theme.colors;
        let (muted, bright) = (colors.foreground_muted, colors.foreground);
        let group = name.as_str().to_owned();
        let front = match is_busy {
            true => {
                spinner_of(Name::of(name.as_str(), "spinner"), icon::XS, muted).into_any_element()
            }
            false => self
                .muted_icon(icon, icon::XS)
                .group_hover(group.clone(), move |icon| icon.text_color(bright))
                .into_any_element(),
        };
        let button = div()
            .group(group.clone())
            .named(name.clone())
            .role(Role::Button)
            .aria_label(label)
            .h(match self.sizing {
                Sizing::Pointer => px(28.),
                Sizing::Touch => px(32.),
            })
            .px(px(13.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .rounded(radius::FULL)
            .active(|button| button.opacity(0.85))
            // It can be in a row that is pressed too.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(front)
            .child(
                self.small(label)
                    // Without an ID, GPUI does not color its letters under a mouse.
                    .id("label")
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .when(!is_busy, |text| {
                        text.group_hover(group, move |text| text.text_color(bright))
                    }),
            );
        Control::new(name, button, Ring::Around(radius::FULL)).disabled(is_busy)
    }

    /// For something that an agent can be given.
    pub(crate) fn chat_button(&self, name: Name) -> Control {
        self.button((name, "Add to chat"), Icon::MessageSquarePlus, false)
    }
}

/// What is at the end of a row.
pub(crate) fn at_end() -> Div {
    div().flex_none().ml_auto().flex().items_center().gap_2()
}
