//! The round button at the end of the box.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, FontWeight, Role, Stateful, Window, div, px};
use paseo_composer::{Button, SendKey, Situation};
use paseo_shortcuts::Action;
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::{Name, Named};
use paseo_ui::shortcut::Shortcut;
use paseo_ui::shortcuts::KeyHint;
use paseo_ui::theme::{ActiveTheme, radius};
use paseo_ui::tight::tight;

use crate::names;
use crate::sizes::Sizes;

/// The same in every theme.
const STOP: Color = Color::hex(0xdc2626);

fn disc(
    name: Name,
    label: &'static str,
    color: Color,
    content: AnyElement,
    sizes: Sizes,
) -> Stateful<Div> {
    div()
        .named(name)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .ml(sizes.before_last)
        .size(sizes.disc)
        .rounded(radius::FULL)
        .bg(color)
        .flex()
        .items_center()
        .justify_center()
        .child(content)
}

/// Its tooltip comes at once.
fn control(
    name: Name,
    disc: Stateful<Div>,
    tip: &'static str,
    keys: impl Into<KeyHint>,
) -> Control {
    let tooltip = Tooltip::new(tip, Side::Top).shortcut(keys);
    Control::new(name, disc, Ring::Around(radius::FULL)).tooltip(tooltip.at_once())
}

/// `press` sends or stops, as the button says.
pub(crate) fn draw(
    button: Button,
    situation: Situation,
    is_connected: bool,
    is_stopping: bool,
    press: Press,
    sizes: Sizes,
    cx: &App,
) -> Control {
    let colors = &cx.theme().colors;
    if button == Button::Stop {
        return stop(is_connected, is_stopping, press, sizes, cx);
    }
    let is_sending = button == Button::Sending;
    let interrupts = is_sending && situation.is_working;
    let is_disabled = !interrupts && button != Button::Send;
    let shade = |color: Color| shade(color, is_disabled, cx);
    let color = shade(colors.accent_foreground);
    let content = if is_sending {
        spinner(names::SPINNER, SpinnerSize::Small, color).into_any_element()
    } else {
        let arrow = Icon::ArrowUp.draw(sizes.glyph, sizes.sizing);
        arrow.text_color(color).into_any_element()
    };
    let label = if interrupts {
        "Interrupt agent"
    } else {
        situation.label()
    };
    let disc = disc(names::SEND, label, shade(colors.accent), content, sizes)
        .when(!is_disabled, |disc| disc.active(|disc| disc.opacity(0.7)));
    let hint = situation.hint().filter(|_| !is_sending);
    let disc = disc.when_some(hint, Stateful::aria_description);
    let keys = match situation.key {
        SendKey::Return => Shortcut::alone("⏎"),
        SendKey::WithCommand => Shortcut::same("⏎"),
    };
    control(names::SEND, disc, situation.short_label(), keys)
        .inert(is_disabled)
        .on_click(press)
}

/// Makes a new workspace with what is written.
pub(crate) fn create(button: Button, press: Press, sizes: Sizes, cx: &App) -> Control {
    const LABEL: &str = "Create";
    let colors = &cx.theme().colors;
    let is_disabled = button != Button::Send;
    let color = shade(colors.accent_foreground, is_disabled, cx);
    let content = if button == Button::Sending {
        spinner(names::SPINNER, SpinnerSize::Small, color).into_any_element()
    } else {
        let sign = Icon::CornerDownLeft.draw(sizes.glyph, sizes.sizing);
        sign.text_color(color).into_any_element()
    };
    let accent = shade(colors.accent, is_disabled, cx);
    let disc = disc(names::CREATE, LABEL, accent, content, sizes)
        .when(!is_disabled, |disc| disc.active(|disc| disc.opacity(0.7)));
    control(names::CREATE, disc, LABEL, Shortcut::alone("⏎"))
        .inert(is_disabled)
        .on_click(press)
}

/// Starts a terminal in a new workspace. Where nothing can be written, it says so with a word.
pub(crate) fn launch(
    button: Button,
    has_label: bool,
    press: Press,
    sizes: Sizes,
    window: &Window,
    cx: &App,
) -> Control {
    const LABEL: &str = "Launch";
    let theme = cx.theme();
    let is_disabled = button != Button::Send;
    let color = shade(theme.colors.accent_foreground, is_disabled, cx);
    let content = if button == Button::Sending {
        spinner(names::SPINNER, SpinnerSize::Small, color).into_any_element()
    } else if has_label {
        div()
            .text_size(theme.font_sizes.base)
            .line_height(lines(window).0)
            .font_weight(FontWeight::MEDIUM)
            .text_color(color)
            .child(tight(LABEL))
            .into_any_element()
    } else {
        let arrow = Icon::ArrowUp.draw(sizes.glyph, sizes.sizing);
        arrow.text_color(color).into_any_element()
    };
    let accent = shade(theme.colors.accent, is_disabled, cx);
    let disc = disc(names::LAUNCH, LABEL, accent, content, sizes)
        .when(has_label, |disc| disc.w_auto().min_w(sizes.disc).px_3())
        .when(!is_disabled, |disc| disc.active(|disc| disc.opacity(0.7)));
    control(names::LAUNCH, disc, LABEL, Shortcut::alone("⏎"))
        .inert(is_disabled)
        .on_click(press)
}

/// Pale on the box, if nothing happens on a press.
fn shade(color: Color, is_disabled: bool, cx: &App) -> Color {
    if is_disabled {
        color.half_on(cx.theme().colors.surface1)
    } else {
        color
    }
}

fn stop(is_connected: bool, is_stopping: bool, press: Press, sizes: Sizes, cx: &App) -> Control {
    let white = shade(Color::WHITE, !is_connected, cx);
    let content = if is_stopping {
        spinner(names::SPINNER, SpinnerSize::Small, white).into_any_element()
    } else {
        // Lucide's square with its line, filled.
        let part = sizes.glyph / 24.;
        let line = 2.;
        div()
            .size(part * (18. + line))
            .rounded(part * (2. + line / 2.))
            .bg(white)
            .into_any_element()
    };
    let label = if is_stopping {
        "Canceling agent"
    } else {
        "Stop agent"
    };
    let disc = disc(
        names::STOP,
        label,
        shade(STOP, !is_connected, cx),
        content,
        sizes,
    )
    .when(is_connected, |disc| disc.active(|disc| disc.opacity(0.7)))
    .min_w(px(0.));
    control(names::STOP, disc, "Interrupt", Action::InterruptAgent)
        .inert(!is_connected)
        .on_click(press)
}
