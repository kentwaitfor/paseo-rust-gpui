//! What shows when the app knows no daemon: the ways to connect to one.

use gpui::prelude::*;
use gpui::{App, FontWeight, Role, Stateful, Window, div, px, svg};

use crate::control::{Control, Press, Ring};
use crate::font::lines;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{self, Name, Named};
use crate::shell::Asked;
use crate::startup::MARK;
use crate::theme::{ActiveTheme, Theme, radius};

const SITE: &str = "https://paseo.sh";
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

/// A way to connect.
struct Way {
    name: Name,
    label: &'static str,
    icon: Icon,
    /// `None` where nothing opens yet.
    asks: Option<Asked>,
}

const SCAN: Way = Way {
    name: names::WELCOME_SCAN,
    label: "Scan QR code",
    icon: Icon::QrCode,
    asks: None,
};
const DIRECT: Way = Way {
    name: names::WELCOME_DIRECT,
    label: "Direct connection",
    icon: Icon::Link,
    asks: Some(Asked::DirectConnection),
};
const SSH: Way = Way {
    name: names::WELCOME_SSH,
    label: "Remote SSH",
    icon: Icon::Terminal,
    asks: Some(Asked::RemoteSsh),
};
const PASTE: Way = Way {
    name: names::WELCOME_PASTE,
    label: "Paste pairing link",
    icon: Icon::ClipboardPaste,
    asks: Some(Asked::PairingLink),
};

/// The first one stands out.
const WAYS: &[Way] = if cfg!(target_os = "ios") {
    &[SCAN, DIRECT, PASTE]
} else if cfg!(target_family = "wasm") {
    &[DIRECT, PASTE]
} else {
    &[DIRECT, SSH, PASTE]
};

/// `ask` makes a press that asks for something.
pub(crate) fn welcome(
    ask: impl Fn(Asked) -> Press,
    sizing: Sizing,
    bottom: f32,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let (line, small_line) = lines(window);
    let theme = cx.theme();
    let copy = div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .mb_12()
        .line_height(line)
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .child("Welcome to Paseo"),
        )
        .child(
            div()
                .text_color(theme.colors.foreground_muted)
                .child("Connect your computer to get started"),
        )
        .when(cfg!(target_os = "ios"), |copy| {
            copy.child(site(sizing, theme))
        });
    let ways = WAYS.iter().enumerate();
    let ways = ways.map(|(place, way)| {
        let button = button(way, place == 0, sizing, theme);
        match way.asks {
            Some(asked) => button.on_click(ask(asked)),
            None => button,
        }
    });
    let ways: Vec<_> = ways.collect();
    let content = div()
        .w_full()
        .flex_grow(1.)
        .flex_shrink_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(
            svg()
                .data(MARK)
                .size(px(96.))
                .flex_none()
                .text_color(theme.colors.foreground),
        )
        .child(copy)
        .child(
            div()
                .w_full()
                .max_w(px(420.))
                .flex()
                .flex_col()
                .gap_3()
                .children(ways),
        )
        .child(settings(sizing, theme).on_click(ask(Asked::OpenSettings)));
    div()
        .named(names::WELCOME)
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .min_h_full()
                .flex()
                .flex_col()
                .items_center()
                .p_6()
                .pb(px(24. + bottom))
                .child(content)
                .child(
                    div()
                        .flex_none()
                        .mt_6()
                        .text_size(theme.font_sizes.sm)
                        .line_height(small_line)
                        .text_color(theme.colors.foreground_muted)
                        .child(VERSION),
                ),
        )
}

fn button(way: &Way, stands_out: bool, sizing: Sizing, theme: &Theme) -> Control {
    let colors = &theme.colors;
    let (color, ground, border) = if stands_out {
        (colors.accent_foreground, colors.accent, colors.accent)
    } else {
        (colors.foreground, colors.surface2, colors.border)
    };
    let button = named(&way.name, way.label)
        .w_full()
        .h(px(52.))
        .gap_3()
        .rounded(radius::XL)
        .border_1()
        .border_color(border)
        .bg(ground)
        .text_color(color)
        .child(way.icon.draw(px(18.), sizing).text_color(color))
        .child(way.label);
    Control::new(way.name.clone(), button, Ring::Missing)
}

fn settings(sizing: Sizing, theme: &Theme) -> Control {
    let (height, padding) = match sizing {
        Sizing::Touch => (px(44.), px(24.)),
        Sizing::Pointer => (px(32.), px(16.)),
    };
    let (muted, foreground) = (theme.colors.foreground_muted, theme.colors.foreground);
    let name = names::WELCOME_SETTINGS;
    let button = named(&name, "Settings")
        .group("welcome-settings")
        .mt_6()
        .h(height)
        .px(padding + px(1.))
        .gap_2()
        .rounded(radius::FULL)
        .text_color(muted)
        .hover(move |button| button.text_color(foreground))
        .active(|button| button.opacity(0.85))
        .child(
            Icon::Settings
                .draw(px(14.), sizing)
                .text_color(muted)
                .group_hover("welcome-settings", move |icon| icon.text_color(foreground)),
        )
        .child("Settings");
    Control::new(name, button, Ring::Around(radius::FULL))
}

fn site(sizing: Sizing, theme: &Theme) -> Control {
    let accent = theme.colors.accent;
    let link = named(&names::WELCOME_SITE, "paseo.sh")
        .role(Role::Link)
        .gap(px(6.))
        .text_color(accent)
        .child("paseo.sh")
        .child(Icon::ExternalLink.draw(px(14.), sizing).text_color(accent));
    Control::new(names::WELCOME_SITE, link, Ring::Missing)
        .on_click(Box::new(|_, _, cx| cx.open_url(SITE)))
}

fn named(name: &Name, label: &'static str) -> Stateful<gpui::Div> {
    div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .line_height(px(17.))
        .font_weight(FontWeight::MEDIUM)
}
