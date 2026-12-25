//! A bar that stays over the end of the list in the sidebar while the user picks out several of its
//! rows. Short messages come above it.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Role, SharedString, Stateful, Window, div};

use super::{Fade, INSET, card, sizing};
use crate::button::{Look, Use, text_button};
use crate::control::{Control, Ring, Tooltip};
use crate::floating::Side;
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::shortcut::Shortcut;
use crate::theme::{ActiveTheme, icon, radius};

/// What the user did with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarEvent {
    /// They pressed its button.
    Pressed,
    /// They pressed the cross at its end.
    Closed,
    /// They closed the sidebar. The bar is there again with it.
    Hidden,
}

type Hear = Rc<dyn Fn(BarEvent, &mut App)>;

/// Each part has its name and its text.
#[derive(Clone)]
pub struct Bar {
    pub name: Name,
    pub text: (Name, SharedString),
    pub button: (Name, SharedString),
    /// While what the button began is running, the bar can't be closed either.
    pub state: Use,
    pub close: (Name, SharedString),
    pub hear: Hear,
}

/// The bar that is there, or was until just now.
pub(super) struct Kept {
    pub(super) bar: Option<Bar>,
    pub(super) is_leaving: bool,
    pub(super) fade: Fade,
}

impl Kept {
    pub(super) const NONE: Self = Self {
        bar: None,
        is_leaving: true,
        fade: Fade::HIDDEN,
    };
}

impl Bar {
    fn on_press(&self, event: BarEvent) -> crate::control::Press {
        let hear = self.hear.clone();
        Box::new(move |_, _, cx| hear(event, cx))
    }

    pub(super) fn draw(&self, is_leaving: bool, window: &Window, cx: &App) -> Stateful<gpui::Div> {
        let theme = cx.theme();
        let sizing = sizing(window);
        let size = theme.font_sizes.base;
        let (name, text) = self.text.clone();
        let text = div()
            .named(name)
            .min_w_0()
            .truncate()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(theme.colors.foreground)
            .child(text);
        let named = self.button.clone();
        let mut button = text_button(named, Look::Small, None, self.state, sizing, window, cx);
        let mut close = self.draw_close(sizing, cx);
        if !is_leaving {
            button = button.on_click(self.on_press(BarEvent::Pressed));
            close = close.on_click(self.on_press(BarEvent::Closed));
        }
        card(
            self.name.clone(),
            self.text.1.clone(),
            theme.colors.border,
            theme,
        )
        .when(!is_leaving, |card| card.occlude())
        .py(INSET)
        .pl(gpui::px(14.))
        .pr(INSET)
        .rounded(Look::Small.height(sizing) / 2. + INSET)
        .gap_3()
        .child(text)
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .child(button)
                .child(close),
        )
    }

    fn draw_close(&self, sizing: Sizing, cx: &App) -> Control {
        let theme = cx.theme();
        let (name, label) = self.close.clone();
        let highlight = theme.colors.interaction_highlight;
        let is_disabled = self.state == Use::Running;
        let size = match sizing {
            Sizing::Pointer => icon::SM,
            Sizing::Touch => gpui::px(18.),
        };
        let button = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(label.clone())
            .size(Look::Small.height(sizing))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::FULL)
            .when(!is_disabled, |button| {
                button
                    .hover(move |style| style.bg(highlight))
                    .active(move |style| style.bg(highlight))
            })
            .child(
                Icon::X
                    .draw(size, sizing)
                    .text_color(theme.colors.foreground_muted),
            );
        let tooltip = Tooltip::new(label, Side::Top)
            .small()
            .shortcut(Shortcut::alone("Esc"));
        Control::new(name, button, Ring::Inside(radius::FULL))
            .disabled(is_disabled)
            .tooltip(tooltip)
    }
}
