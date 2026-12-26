//! The ways to add a daemon.

use gpui::prelude::*;
use gpui::{App, Context, EventEmitter, Role, SharedString, Window, div, px};
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::theme::{ActiveTheme, radius};

use crate::names;

/// The user wants to add one in this way. Paseo also has a camera for QR codes, which is not
/// there yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Direct,
    /// Only on a computer, which has a program for it.
    RemoteSsh,
    PairingLink,
}

impl Way {
    const ALL: &[Self] = if cfg!(any(target_family = "wasm", target_os = "ios")) {
        &[Self::Direct, Self::PairingLink]
    } else {
        &[Self::Direct, Self::RemoteSsh, Self::PairingLink]
    };

    const fn name(self) -> Name {
        match self {
            Self::Direct => names::WAY_DIRECT,
            Self::RemoteSsh => names::WAY_SSH,
            Self::PairingLink => names::WAY_LINK,
        }
    }

    const fn icon(self) -> Icon {
        match self {
            Self::Direct => Icon::Link,
            Self::RemoteSsh => Icon::Terminal,
            Self::PairingLink => Icon::ClipboardPaste,
        }
    }

    const fn texts(self) -> [&'static str; 2] {
        match self {
            Self::Direct => ["Direct connection", "Local network or VPN."],
            Self::RemoteSsh => ["Remote SSH", "Connect through the desktop SSH client."],
            Self::PairingLink => ["Paste pairing link", "Encrypted relay connection."],
        }
    }

    fn draw(self, sizing: Sizing, window: &Window, cx: &App) -> Control {
        let colors = &cx.theme().colors;
        let [label, more] = self.texts();
        let texts = div()
            .flex_1()
            .min_w_0()
            .text_size(cx.theme().font_sizes.base)
            .line_height(lines(window).0)
            .text_color(colors.foreground)
            .child(label)
            .child(div().mt_1().text_color(colors.foreground_muted).child(more));
        let row = div()
            .named(self.name())
            .role(Role::Button)
            .aria_label(label)
            .flex()
            .items_center()
            .gap_4()
            .p_4()
            .rounded(radius::XL)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface2)
            .child(
                self.icon()
                    .draw(px(18.), sizing)
                    .text_color(colors.foreground),
            )
            .child(texts);
        Control::new(self.name(), row, Ring::Missing)
    }
}

/// Says with [`Way`] which one the user chose.
#[derive(Debug, Default)]
pub struct Ways;

impl EventEmitter<Way> for Ways {}
impl EventEmitter<Done> for Ways {}

impl Filling for Ways {
    fn title(&self) -> SharedString {
        "Add connection".into()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ways = Way::ALL.iter().map(|&way| {
            way.draw(sizing, window, cx)
                .on_click(Box::new(cx.listener(move |_, _, _, cx| {
                    cx.emit(Done);
                    cx.emit(way);
                })))
        });
        div().flex().flex_col().gap_4().children(ways)
    }

    fn has_footer(&self) -> bool {
        false
    }
}
