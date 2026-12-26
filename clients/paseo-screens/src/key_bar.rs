//! The keys that the keyboard of a phone lacks, below a terminal.

use gpui::prelude::*;
use gpui::{
    AnyElement, Div, FontWeight, MouseButton, Pixels, Role, Stateful, WindowInsets, canvas, div, px,
};
use gpui::{Context, Window};
use paseo_terminal::keyboard::{Held, Key};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::device::PhoneApp;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::names;
use crate::terminal::TerminalPane;

const HEIGHT: Pixels = px(34.);
/// The rows get no wider.
const MOST: Pixels = px(880.);
/// From here on, one row is enough.
const ONE_ROW: Pixels = px(660.);
/// Below it, only three keys fit beside each other.
const THREE_KEYS: Pixels = px(300.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Modifier {
    Control,
    Shift,
    Alt,
}

impl Modifier {
    fn of(self, held: &mut Held) -> &mut bool {
        match self {
            Self::Control => &mut held.control,
            Self::Shift => &mut held.shift,
            Self::Alt => &mut held.alt,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Button {
    Send(Key),
    Hold(Modifier),
    /// Always there, because nothing tells whether the clipboard is empty without reading it. Paseo
    /// makes it pale then.
    Paste,
    /// Shows the keyboard of the phone, or hides it.
    Keyboard,
}

use Button::{Keyboard, Paste};

const ESCAPE: Button = Button::Send(Key::Escape);
const TAB: Button = Button::Send(Key::Tab);
const UP: Button = Button::Send(Key::Up);
const DOWN: Button = Button::Send(Key::Down);
const LEFT: Button = Button::Send(Key::Left);
const RIGHT: Button = Button::Send(Key::Right);
const ENTER: Button = Button::Send(Key::Enter);
const CONTROL: Button = Button::Hold(Modifier::Control);
const SHIFT: Button = Button::Hold(Modifier::Shift);
const ALT: Button = Button::Hold(Modifier::Alt);

const TWO: &[&[Button]] = &[
    &[ESCAPE, TAB, CONTROL, UP, SHIFT, Keyboard],
    &[ALT, Paste, LEFT, DOWN, RIGHT, ENTER],
];
const ONE: &[&[Button]] = &[&[
    ESCAPE, TAB, CONTROL, ALT, SHIFT, LEFT, DOWN, UP, RIGHT, Paste, Keyboard, ENTER,
]];
const FOUR: &[&[Button]] = &[
    &[ESCAPE, TAB, CONTROL],
    &[ALT, SHIFT, Keyboard],
    &[Paste, UP, ENTER],
    &[LEFT, DOWN, RIGHT],
];

/// `width` is `None` until they were drawn once.
fn rows(width: Option<Pixels>, is_compact: bool) -> &'static [&'static [Button]] {
    match width {
        Some(width) if width < THREE_KEYS => FOUR,
        Some(width) if width >= ONE_ROW && !is_compact => ONE,
        _ => TWO,
    }
}

impl Button {
    fn name(self) -> Name {
        let key = names::terminal_key;
        match self {
            Self::Send(Key::Escape) => key("esc"),
            Self::Send(Key::Tab) => key("tab"),
            Self::Send(Key::Up) => key("up"),
            Self::Send(Key::Down) => key("down"),
            Self::Send(Key::Left) => key("left"),
            Self::Send(Key::Right) => key("right"),
            Self::Send(_) => key("enter"),
            Self::Hold(Modifier::Control) => key("ctrl"),
            Self::Hold(Modifier::Shift) => key("shift"),
            Self::Hold(Modifier::Alt) => key("alt"),
            Self::Paste => names::TERMINAL_PASTE_KEY,
            Self::Keyboard => names::TERMINAL_KEYBOARD,
        }
    }

    /// What is on it, or what it is called if that is an icon.
    fn label(self, hides: bool) -> &'static str {
        match self {
            Self::Send(Key::Escape) => "Esc",
            Self::Send(Key::Tab) => "Tab",
            Self::Send(Key::Up) => "↑",
            Self::Send(Key::Down) => "↓",
            Self::Send(Key::Left) => "←",
            Self::Send(Key::Right) => "→",
            Self::Send(_) => "Enter",
            Self::Hold(Modifier::Control) => "Ctrl",
            Self::Hold(Modifier::Shift) => "Shift",
            Self::Hold(Modifier::Alt) => "Alt",
            Self::Paste => "Paste",
            Self::Keyboard if hides => "Hide keyboard",
            Self::Keyboard => "Show keyboard",
        }
    }
}

/// What is below the terminal, and what the user did with it.
#[derive(Debug, Default)]
pub(crate) struct KeyBar {
    /// They go with the next key.
    pub(crate) held: Held,
    /// A press hides the keyboard.
    pub(crate) hides: bool,
    width: Option<Pixels>,
    /// How much of the terminal the keyboard covered in the last picture.
    covered: Pixels,
}

impl KeyBar {
    pub(crate) fn toggle(&mut self, modifier: Modifier) {
        let held = modifier.of(&mut self.held);
        *held = !*held;
    }

    /// Whether the keyboard covers more or less than before. Then the button follows it.
    pub(crate) fn follow_keyboard(&mut self, covered: Pixels) -> bool {
        let is_new = self.covered != covered;
        if (self.covered > px(0.)) != (covered > px(0.)) {
            self.hides = covered > px(0.);
        }
        self.covered = covered;
        is_new
    }

    pub(crate) fn draw(
        &self,
        is_compact: bool,
        window: &Window,
        cx: &Context<TerminalPane>,
    ) -> Option<AnyElement> {
        let is_app = PhoneApp::is_here(cx);
        if !is_compact && !is_app {
            return None;
        }
        let colors = &cx.theme().colors;
        let rows = rows(self.width, is_compact).iter().map(|row| {
            let buttons = row
                .iter()
                .filter(|button| is_app || **button != Paste)
                .map(|button| self.button(*button, window, cx));
            div().flex().items_center().gap_1().children(buttons)
        });
        let pane = cx.weak_entity();
        let measure = canvas(
            move |bounds, _, cx| {
                // The pane is being drawn.
                cx.defer(move |cx| {
                    let _ = pane.update(cx, |pane, cx| {
                        let width = Some(bounds.size.width);
                        if pane.keys.width != width {
                            pane.keys.width = width;
                            cx.notify();
                        }
                    });
                });
            },
            |_, (), _, _| {},
        );
        let bar = div()
            .named(names::TERMINAL_KEYS)
            .flex_none()
            .flex()
            .justify_center()
            .p_2()
            .border_t_1()
            .border_color(colors.border)
            .bg(colors.surface0)
            .child(
                div()
                    .relative()
                    .w_full()
                    .max_w(MOST)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(measure.absolute().inset_0())
                    .children(rows),
            );
        Some(bar.into_any_element())
    }

    fn button(
        &self,
        button: Button,
        window: &Window,
        cx: &Context<TerminalPane>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let (colors, size) = (&theme.colors, theme.font_sizes.base);
        let mut held = self.held;
        let is_held = matches!(button, Button::Hold(modifier) if *modifier.of(&mut held));
        let (border, back, front) = if is_held {
            (colors.primary, colors.surface2, colors.foreground)
        } else if button == Paste {
            (
                colors.border_accent,
                colors.surface1,
                colors.foreground_muted,
            )
        } else {
            (colors.border, colors.surface1, colors.foreground_muted)
        };
        let label = button.label(self.hides);
        let face = if button == Keyboard {
            let icon = if self.hides {
                Icon::KeyboardOff
            } else {
                Icon::Keyboard
            };
            icon.draw(icon::MD, Sizing::Pointer)
                .text_color(front)
                .into_any_element()
        } else {
            label.into_any_element()
        };
        let name = button.name();
        let element = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(label)
            .when(matches!(button, Button::Hold(_)), |key| {
                key.aria_selected(is_held)
            })
            .flex_1()
            .min_w_0()
            .h(HEIGHT)
            .px_1()
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .border_1()
            .border_color(border)
            .bg(back)
            .text_size(size)
            .line_height(line_height(size, window))
            .font_weight(FontWeight::MEDIUM)
            .text_color(front)
            .map(|key| lit(key, colors.surface2))
            .map(|key| keep_keyboard(key, cx))
            .child(face);
        let press: Press = Box::new(cx.listener(move |pane, _, window, cx| {
            pane.press_button(button, window, cx);
        }));
        Control::new(name, element, Ring::Around(radius::MD)).on_click(press)
    }
}

/// While the mouse is on it, or a finger presses it.
fn lit(button: Stateful<Div>, back: Color) -> Stateful<Div> {
    button
        .hover(move |style| style.bg(back))
        .active(move |style| style.bg(back))
}

/// The keyboard of a phone would leave with the focus.
fn keep_keyboard(button: Stateful<Div>, cx: &Context<TerminalPane>) -> Stateful<Div> {
    button.when(Pointer::of(cx).is_finger(), |button| {
        button.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
    })
}

/// It floats over the end of the terminal while something is selected.
pub(crate) fn copy_button(window: &Window, cx: &Context<TerminalPane>) -> impl IntoElement {
    const BACK: Color = Color::hex(0x20_2020).alpha(0.86);
    const LIT: Color = Color::hex(0x30_3030).alpha(0.92);
    let size = cx.theme().font_sizes.sm;
    let button = div()
        .named(names::TERMINAL_COPY_KEY)
        .role(Role::Button)
        .aria_label("Copy")
        .px_3()
        .py_1()
        .rounded(radius::LG)
        .bg(BACK)
        .text_size(size)
        .line_height(line_height(size, window))
        .font_weight(FontWeight::MEDIUM)
        .text_color(Color::hex(0xf5_f5f5))
        .map(|button| lit(button, LIT))
        .map(|button| keep_keyboard(button, cx))
        .child("Copy");
    let button = Control::new(names::TERMINAL_COPY_KEY, button, Ring::Around(radius::LG))
        .on_click(Box::new(cx.listener(|pane, _, _, cx| pane.copy(cx))));
    // The terminal below would drop the selection before it is copied.
    div()
        .absolute()
        .right_3()
        .bottom_12()
        .occlude()
        .child(button)
}

/// How much the keyboard of a phone covers, beyond what the system always covers.
pub(crate) fn covered(insets: &WindowInsets, is_app: bool) -> Pixels {
    /// iOS tells of less while it only shows a bar with suggestions.
    const LEAST: Pixels = px(120.);
    let height = insets.ime.bottom;
    if is_app && height < LEAST {
        return px(0.);
    }
    (height - insets.safe_area.bottom).max(px(0.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_follow_the_width() {
        assert_eq!(rows(None, false), TWO);
        assert_eq!(rows(Some(px(299.)), true), FOUR);
        assert_eq!(rows(Some(px(300.)), true), TWO);
        assert_eq!(rows(Some(px(659.)), false), TWO);
        assert_eq!(rows(Some(px(660.)), false), ONE);
        assert_eq!(rows(Some(px(700.)), true), TWO);
        // Each of them has all the keys.
        let count = |rows: &[&[Button]]| rows.concat().len();
        assert_eq!([ONE, TWO, FOUR].map(count), [12; 3]);
    }

    #[test]
    fn the_button_follows_the_keyboard() {
        let mut keys = KeyBar::default();
        assert!(!keys.follow_keyboard(px(0.)));
        assert!(keys.follow_keyboard(px(300.)) && keys.hides);
        // The user hides it, and it is on its way.
        keys.hides = false;
        assert!(keys.follow_keyboard(px(200.)) && !keys.hides);
        assert!(keys.follow_keyboard(px(0.)) && !keys.hides);
    }
}
