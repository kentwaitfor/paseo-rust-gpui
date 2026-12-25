//! What a mouse and a keyboard have in common for everything that can be pressed: a tooltip while
//! it is pointed at, and a ring while the keyboard is on it.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle,
    Pixels, Role, SharedString, Stateful, Subscription, Task, Window, div, point, px,
};

use crate::floating::{Side, beside};
use crate::font::lines;
use crate::names::{Name, Named};
use crate::pointer::Pointer;
use crate::shortcut::{Keyboard, Shortcut};
use crate::theme::{ActiveTheme, Theme, radius};

/// What a press does.
pub type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// How long the mouse rests on most buttons before their tooltip comes.
pub const DELAY: Duration = Duration::from_millis(300);
const FADE: Duration = Duration::from_millis(80);

/// What a tooltip says and where.
#[derive(Debug, Clone)]
pub struct Tooltip {
    pub label: SharedString,
    pub shortcut: Option<Shortcut>,
    pub side: Side,
    pub delay: Duration,
}

impl Tooltip {
    pub fn new(label: impl Into<SharedString>, side: Side) -> Self {
        Self {
            label: label.into(),
            shortcut: None,
            side,
            delay: DELAY,
        }
    }

    pub fn shortcut(self, shortcut: Shortcut) -> Self {
        Self {
            shortcut: Some(shortcut),
            ..self
        }
    }

    pub fn at_once(self) -> Self {
        Self {
            delay: Duration::ZERO,
            ..self
        }
    }
}

/// A tooltip that tells more than what the button is called.
pub struct Details {
    pub side: Side,
    pub delay: Duration,
    pub content: AnyElement,
}

enum Hint {
    Tooltip(Tooltip),
    Details(Details),
}

impl Hint {
    fn delay(&self) -> Duration {
        match self {
            Self::Tooltip(tooltip) => tooltip.delay,
            Self::Details(details) => details.delay,
        }
    }

    fn side(&self) -> Side {
        match self {
            Self::Tooltip(tooltip) => tooltip.side,
            Self::Details(details) => details.side,
        }
    }

    fn draw(self, name: Name, window: &Window, cx: &App) -> Stateful<Div> {
        match self {
            Self::Tooltip(tooltip) => tooltip.draw(name, window, cx),
            Self::Details(details) => bubble(name, cx.theme()).child(details.content),
        }
    }
}

/// Where the ring of the keyboard's focus is.
#[derive(Debug, Clone, Copy)]
pub enum Ring {
    /// The original forgets it on some.
    Missing,
    /// Along the edge, inside. For what is close to something else.
    Inside(Pixels),
    /// At a distance around something with this radius.
    Around(Pixels),
}

impl Ring {
    const WIDTH: Pixels = px(2.);
    const DISTANCE: Pixels = px(2.);

    fn draw(self, theme: &Theme) -> Option<Div> {
        let beyond = Self::WIDTH + Self::DISTANCE;
        let (inset, radius) = match self {
            Self::Missing => return None,
            Self::Inside(radius) => (px(0.), radius),
            Self::Around(radius) if radius == px(0.) => (-beyond, radius),
            Self::Around(radius) => (-beyond, radius + beyond),
        };
        let ring = div()
            .absolute()
            .top(inset)
            .bottom(inset)
            .left(inset)
            .right(inset)
            .rounded(radius)
            .border_2()
            .border_color(theme.colors.ring);
        Some(ring)
    }
}

enum Stage {
    Hidden,
    Waiting { _show: Task<()> },
    Shown,
    Leaving { _hide: Task<()> },
}

impl Stage {
    fn change_after(time: Duration, to: fn() -> Self, cx: &Context<Self>) -> Task<()> {
        let wait = cx.background_executor().timer(time);
        cx.spawn(async move |stage, cx| {
            wait.await;
            // The button may be gone by then.
            let _ = stage.update(cx, |stage, cx| {
                *stage = to();
                cx.notify();
            });
        })
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        self.enter(Duration::ZERO, cx);
    }

    fn enter(&mut self, delay: Duration, cx: &mut Context<Self>) {
        *self = if delay.is_zero() {
            Self::Shown
        } else {
            Self::Waiting {
                _show: Self::change_after(delay, || Self::Shown, cx),
            }
        };
        cx.notify();
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        match self {
            Self::Shown => {
                *self = Self::Leaving {
                    _hide: Self::change_after(FADE, || Self::Hidden, cx),
                }
            }
            Self::Waiting { .. } => *self = Self::Hidden,
            Self::Hidden | Self::Leaving { .. } => return,
        }
        cx.notify();
    }
}

struct State {
    focus: FocusHandle,
    /// The keyboard went here, and not the mouse.
    has_keyboard: bool,
    stage: Entity<Stage>,
    _focused: [Subscription; 2],
}

impl State {
    fn new(has_tooltip: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_index(0).tab_stop(true);
        let stage = cx.new(|_| Stage::Hidden);
        Self {
            // They run while the window draws, when a change would not be noticed.
            _focused: [
                cx.on_focus(&focus, window, move |_, window, cx| {
                    cx.defer_in(window, move |state, window, cx| {
                        state.has_keyboard = window.last_input_was_keyboard();
                        if state.has_keyboard && has_tooltip {
                            state.stage.update(cx, Stage::show);
                        }
                        cx.notify();
                    });
                }),
                cx.on_blur(&focus, window, |_, window, cx| {
                    cx.defer_in(window, |state, _, cx| {
                        state.has_keyboard = false;
                        state.stage.update(cx, Stage::leave);
                        cx.notify();
                    });
                }),
            ],
            focus,
            has_keyboard: false,
            stage,
        }
    }

    fn hover(&mut self, hovered: bool, delay: Duration, cx: &mut Context<Self>) {
        let has_keyboard = self.has_keyboard;
        self.stage.update(cx, |stage, cx| match (hovered, stage) {
            (true, stage @ (Stage::Hidden | Stage::Leaving { .. })) => stage.enter(delay, cx),
            (true, Stage::Waiting { .. } | Stage::Shown) => {}
            // The keyboard is still there.
            (false, Stage::Shown) if has_keyboard => {}
            (false, stage) => stage.leave(cx),
        });
    }
}

/// Something to press.
#[derive(IntoElement)]
pub struct Control {
    name: Name,
    button: Stateful<Div>,
    ring: Ring,
    hint: Option<Hint>,
    is_disabled: bool,
}

impl Control {
    pub const fn new(name: Name, button: Stateful<Div>, ring: Ring) -> Self {
        Self {
            name,
            button,
            ring,
            hint: None,
            is_disabled: false,
        }
    }

    /// It is pale, and a press does nothing. Set this before what a press does.
    pub fn disabled(mut self, is_disabled: bool) -> Self {
        if is_disabled {
            self.button = self.button.opacity(0.5);
        }
        self.inert(is_disabled)
    }

    /// As [`Control::disabled`], but whoever draws it makes it pale.
    pub fn inert(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self
    }

    pub fn tooltip(mut self, tooltip: Tooltip) -> Self {
        self.hint = Some(Hint::Tooltip(tooltip));
        self
    }

    pub fn details(mut self, details: Details) -> Self {
        self.hint = Some(Hint::Details(details));
        self
    }

    pub fn on_click(mut self, press: Press) -> Self {
        if !self.is_disabled {
            self.button = self.button.on_click(press);
        }
        self
    }
}

impl Styled for Control {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.button.style()
    }
}

impl RenderOnce for Control {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            name,
            button,
            ring,
            hint,
            is_disabled,
        } = self;
        // A finger does not rest over anything.
        let hint = hint.filter(|_| !Pointer::of(cx).is_finger());
        let id = Name::of(name.as_str(), "control").shared();
        let state =
            window.use_keyed_state(id, cx, |window, cx| State::new(hint.is_some(), window, cx));
        let State {
            focus,
            has_keyboard,
            stage,
            ..
        } = state.read(cx);
        let ring = has_keyboard.then(|| ring.draw(cx.theme())).flatten();
        let button = button
            .track_focus(focus)
            .relative()
            .when(!is_disabled, Styled::cursor_pointer)
            .children(ring);
        let Some(hint) = hint else {
            return button;
        };
        let leaving = match stage.read(cx) {
            Stage::Hidden | Stage::Waiting { .. } => None,
            Stage::Shown => Some(false),
            Stage::Leaving { .. } => Some(true),
        };
        let stage = stage.clone();
        let name = Name::of(name.as_str(), "tooltip");
        let (side, delay) = (hint.side(), hint.delay());
        button
            .on_hover(move |hovered, _, cx| {
                state.update(cx, |state, cx| state.hover(*hovered, delay, cx));
            })
            .on_click(move |_, _, cx| stage.update(cx, Stage::leave))
            .when_some(leaving, |button, leaving| {
                let fade = if leaving { "leaving" } else { "coming" };
                button.child(beside(
                    side,
                    px(8.),
                    hint.draw(name, window, cx).with_animation(
                        fade,
                        Animation::new(FADE),
                        move |tooltip, part| {
                            tooltip.opacity(if leaving { 1. - part } else { part })
                        },
                    ),
                ))
            })
    }
}

/// What the tooltips are in.
fn bubble(name: Name, theme: &Theme) -> Stateful<Div> {
    let shadow = theme.shadows.md;
    div()
        .named(name)
        .role(Role::Tooltip)
        .px_2()
        .py_1()
        .rounded(radius::XL)
        .border_1()
        .border_color(theme.colors.border_accent)
        .bg(theme.colors.popover)
        .shadow(vec![gpui::BoxShadow {
            color: shadow.color.into(),
            offset: point(px(0.), shadow.drop),
            blur_radius: shadow.blur,
            spread_radius: px(0.),
            inset: false,
        }])
}

impl Tooltip {
    fn draw(self, name: Name, window: &Window, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let (line, small_line) = lines(window);
        bubble(name, theme)
            .max_w(px(280.))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_size(theme.font_sizes.base)
                    .line_height(line)
                    .text_color(theme.colors.popover_foreground)
                    .child(self.label),
            )
            .children(
                self.shortcut
                    .map(|shortcut| shortcut.badge(Keyboard::of(cx), small_line, theme)),
            )
    }
}
