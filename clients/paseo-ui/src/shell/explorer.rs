//! The files and the changes of a workspace, at the right of the main area or over it.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, AnyView, Context, CursorStyle, Div, IntoElement, MouseButton, div, px};

use super::{Dragged, MOBILE_APP, Shell};
use crate::button::{Place, header_button};
use crate::control::{Control, Press, Ring, Tooltip};
use crate::floating::Side;
use crate::grab::moves_window;
use crate::icon::Icon;
use crate::layout::{Layout, Overlay, Placement, Sizing};
use crate::names::{self, Name, Named};
use crate::shortcut::Shortcut;
use crate::system_view::covers;
use crate::theme::{ActiveTheme, Theme, radius};
use crate::window_buttons::{self, WindowButtons};

/// How long the mouse rests on its edge before that shows.
pub(super) const HIGHLIGHT_DELAY: Duration = Duration::from_millis(150);

/// What stands beside the main area of a workspace, and how the user left it there.
#[derive(Clone)]
pub struct Explorer {
    /// Its row of tabs.
    pub tabs: AnyView,
    /// Everything below that row.
    pub body: AnyView,
    /// Whether it shows in a wide window. Over the main area it always starts closed.
    pub is_open: bool,
    pub width: f32,
}

/// What the user did to the explorer. Whoever keeps it for the next start wants to know.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExplorerMoved {
    /// It was opened or closed in a wide window.
    Open(bool),
    Width(f32),
    /// It came over the main area or went away from there, which nothing keeps.
    Over(bool),
}

const fn label(open: bool) -> &'static str {
    if open {
        "Close Explorer sidebar"
    } else {
        "Open Explorer sidebar"
    }
}

/// Opens or closes the explorer.
fn toggle(open: bool, dim: bool, sizing: Sizing, press: Press, theme: &Theme) -> Control {
    let name = names::EXPLORER_TOGGLE;
    let color = if dim {
        theme.colors.foreground_extra_muted
    } else {
        theme.colors.foreground_muted
    };
    let radius = if sizing == Sizing::Touch && !dim {
        radius::FULL
    } else {
        radius::MD
    };
    let button = header_button((name.clone(), label(open)), sizing, theme)
        .aria_expanded(open)
        .on_click(press)
        .rounded(radius)
        .child(
            Icon::PanelRight
                .draw(Place::Header.glyph(sizing), sizing)
                .text_color(color),
        );
    let tooltip = Tooltip::new("Toggle Explorer sidebar", Side::Left)
        .shortcut(Shortcut::same("E"))
        .at_once();
    Control::new(name, button, Ring::Inside(radius)).tooltip(tooltip)
}

/// Closes the explorer where it covers the main area.
fn close(sizing: Sizing, press: Press, theme: &Theme) -> Control {
    let name: Name = names::EXPLORER_CLOSE;
    let button = header_button((name.clone(), label(true)), sizing, theme)
        .aria_expanded(true)
        .on_click(press)
        .rounded(radius::FULL)
        .child(
            Icon::X
                .draw(Place::Header.glyph(sizing), sizing)
                .text_color(theme.colors.foreground_muted),
        );
    let tooltip = Tooltip::new(label(true), Side::Bottom).at_once();
    Control::new(name, button, Ring::Inside(radius::FULL)).tooltip(tooltip)
}

impl Shell {
    /// Puts an explorer beside the main area, in place of the one that was there, or takes it away.
    pub fn show_explorer(&mut self, explorer: Option<Explorer>, cx: &mut Context<Self>) {
        self.intent.explorer_open = explorer.as_ref().is_some_and(|own| own.is_open);
        if let Some(own) = &explorer {
            self.intent.explorer_width = own.width;
        }
        self.explorer = explorer;
        if self.explorer.is_none() && self.intent.overlay == Overlay::Explorer {
            self.cover(Overlay::None, cx);
        }
        cx.notify();
    }

    /// Opens the explorer, wherever there is room for it.
    pub fn open_explorer(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        if !self.is_explorer_open(window) {
            self.toggle_explorer(window, cx);
        }
    }

    /// Whoever keeps it says whether it is open in a wide window, for when the user did not do that here.
    pub fn follow_explorer(&mut self, is_open: bool, cx: &mut Context<Self>) {
        if self.explorer.is_some() && self.intent.explorer_open != is_open {
            self.intent.explorer_open = is_open;
            cx.notify();
        }
    }

    /// Whether it is to see, beside the main area or over it.
    pub fn is_explorer_open(&self, window: &gpui::Window) -> bool {
        if super::viewport(window).is_compact() {
            self.intent.overlay == Overlay::Explorer
        } else {
            self.intent.explorer_open
        }
    }

    pub fn toggle_explorer(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        if self.explorer.is_none() {
            return;
        }
        let open = !self.is_explorer_open(window);
        if super::viewport(window).is_compact() {
            self.cover(
                if open {
                    Overlay::Explorer
                } else {
                    Overlay::None
                },
                cx,
            );
        } else {
            self.intent.explorer_open = open;
            cx.emit(ExplorerMoved::Open(open));
            cx.notify();
        }
    }

    fn press_explorer(cx: &Context<Self>) -> Press {
        Box::new(cx.listener(|shell, _, window, cx| shell.toggle_explorer(window, cx)))
    }

    /// The button stays at the corner of the window while the explorer opens and closes, if the
    /// window's own buttons are at the left.
    pub(super) fn keeps_toggle_at_corner(layout: &Layout, buttons: WindowButtons) -> bool {
        buttons == WindowButtons::System && !layout.compact
    }

    pub(super) fn corner_toggle(&self, layout: &Layout, cx: &Context<Self>) -> Option<Div> {
        self.explorer.as_ref()?;
        let open = self.intent.explorer_open;
        let press = Self::press_explorer(cx);
        Some(
            div()
                .absolute()
                .top_0()
                .right_1()
                .h(px(layout.sizing.bar()))
                .border_b_1()
                .flex()
                .items_center()
                .child(toggle(open, true, layout.sizing, press, cx.theme())),
        )
    }

    /// What the header has at its end: the button, or the room for it.
    pub(super) fn header_toggle(
        &self,
        layout: &Layout,
        buttons: WindowButtons,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        self.explorer.as_ref()?;
        let open = match layout.explorer.region.placement {
            Placement::Over => self.intent.overlay == Overlay::Explorer,
            Placement::Docked | Placement::Hidden => self.intent.explorer_open,
        };
        if Self::keeps_toggle_at_corner(layout, buttons) {
            let room = div().size(Place::Header.size(layout.sizing)).flex_none();
            return (!open).then(|| room.mr(px(-8.)).into_any_element());
        }
        let is_full = layout.center.header == crate::layout::Header::Full;
        let press = Self::press_explorer(cx);
        let button = toggle(open, is_full, layout.sizing, press, cx.theme());
        Some(
            button
                .when(is_full, |button| button.mr(px(-8.)))
                // On phones there is no gap between it and the button before it.
                .when(!is_full, |button| button.ml(px(-8.)))
                .into_any_element(),
        )
    }

    fn explorer_content(
        &self,
        explorer: &Explorer,
        layout: &Layout,
        buttons: WindowButtons,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let sizing = layout.sizing;
        let covers = layout.explorer.region.placement == Placement::Over;
        let insets = layout.explorer.region.insets;
        let above = insets.top + if covers && MOBILE_APP { 8. } else { 0. };
        let beside_buttons = if buttons == WindowButtons::Drawn {
            window_buttons::ALL
        } else {
            0.
        };
        let action = if covers {
            let press = Self::press_close(cx.weak_entity());
            Some(close(sizing, press, theme).mr_1().into_any_element())
        } else if Self::keeps_toggle_at_corner(layout, buttons) {
            let room = div().size(Place::Header.size(sizing)).flex_none();
            Some(room.mr_1().into_any_element())
        } else {
            None
        };
        let line = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(1.))
            .bg(theme.colors.border);
        let row = moves_window(div())
            .relative()
            .flex_none()
            .h(px(sizing.bar()))
            .pr(px(beside_buttons))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(explorer.tabs.clone()),
            )
            .children(action)
            .child(line);
        div()
            .size_full()
            .flex()
            .flex_col()
            .pt(px(above))
            .pl(px(insets.left))
            .pr(px(insets.right))
            .bg(theme.colors.surface_sidebar)
            .child(row)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(explorer.body.clone()),
            )
    }

    pub(super) fn docked_explorer(
        &self,
        layout: &Layout,
        buttons: WindowButtons,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let explorer = self.explorer.as_ref()?;
        let region = &layout.explorer.region;
        (region.placement == Placement::Docked).then(|| {
            div()
                .named(names::EXPLORER)
                .relative()
                .flex_none()
                .w(px(region.width))
                .h_full()
                .child(self.explorer_content(explorer, layout, buttons, cx))
                .child(self.explorer_edge(cx))
        })
    }

    /// The line between the main area and the explorer, by which the user moves it.
    fn explorer_edge(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let is_held = self.is_dragged(Dragged::Explorer);
        let highlighted = is_held || self.explorer_edge.is_highlighted();
        let handle = div()
            .named(names::EXPLORER_RESIZE_HANDLE)
            .absolute()
            .occlude()
            .cursor(CursorStyle::ResizeColumn)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, event, _, cx| shell.press_edge(Dragged::Explorer, event, cx)),
            );
        let line = div().absolute().left_0().top_0().bottom_0().w(px(1.));
        // Paseo's app for tablets has no line there, and a grip only while a finger holds it.
        let line = line.when(!MOBILE_APP, |line| line.bg(colors.border));
        if self.intent.touch {
            let grip = match (is_held, MOBILE_APP) {
                (true, _) => 0.3,
                (false, true) => 0.,
                (false, false) => 0.12,
            };
            let grip = div()
                .w(px(4.))
                .h(px(36.))
                .rounded(px(2.))
                .bg(colors.foreground)
                .opacity(grip);
            let target = handle
                .relative()
                .w_full()
                .h(px(88.))
                .flex()
                .items_center()
                .map(|target| {
                    if MOBILE_APP {
                        target.pl(px(2.))
                    } else {
                        target.justify_center()
                    }
                })
                .child(grip);
            return line.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(px(24.))
                    .flex()
                    .items_center()
                    .child(target),
            );
        }
        let highlight = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-1.))
            .w(px(3.))
            .bg(colors.accent);
        line.when(highlighted, |line| line.child(highlight)).child(
            handle
                .top_0()
                .bottom_0()
                .left_0()
                .w(px(10.))
                .on_hover(cx.listener(|shell, hovered, _, cx| {
                    shell.hover_edge(Dragged::Explorer, *hovered, cx);
                })),
        )
    }

    /// The explorer over the main area, or on its way.
    pub(super) fn covering_explorer(
        &self,
        layout: &Layout,
        buttons: WindowButtons,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let explorer = self.explorer.as_ref()?;
        let place = self.slide.how_far(Overlay::Explorer);
        let width = layout.explorer.region.width;
        (place > 0.).then(|| {
            Self::covering(names::EXPLORER_BACKDROP, place, cx).child(
                div()
                    .named(names::EXPLORER)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px((1. - place) * width))
                    .w(px(width))
                    .occlude()
                    .child(covers(px(0.)))
                    .child(self.explorer_content(explorer, layout, buttons, cx)),
            )
        })
    }
}
