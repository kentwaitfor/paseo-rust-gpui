//! What a mouse and a keyboard have in common for everything that can be pressed: a tooltip while
//! it is pointed at, and a ring while the keyboard is on it.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClickEvent, Context, CursorStyle, Div,
    Entity, FocusHandle, Global, KeyDownEvent, MouseButton, Pixels, Point, Role, SharedString,
    Stateful, Subscription, Task, WeakFocusHandle, Window, div, px,
};

use crate::floating::{Align, Side, Spot, beside, beside_made, over};
use crate::font::lines;
use crate::names::{Name, Named};
use crate::pointer::Pointer;
use crate::popup::{IS_NATIVE, backdrop, is_compact};
use crate::shortcuts::KeyHint;
use crate::theme::{ActiveTheme, Theme, radius};

/// What a press does.
pub type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Hears whether the keyboard is on it.
type Focused = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// How long the mouse rests on most buttons before their tooltip comes.
pub const DELAY: Duration = Duration::from_millis(300);
pub(crate) const FADE: Duration = Duration::from_millis(80);
/// How opaque a disabled button is.
pub(crate) const PALE: f32 = 0.5;
/// How wide most tooltips can get.
pub const MOST: Pixels = px(280.);

/// What a tooltip says and where.
#[derive(Debug, Clone)]
pub struct Tooltip {
    pub label: SharedString,
    pub shortcut: Option<KeyHint>,
    pub side: Side,
    pub delay: Duration,
    /// Whether its text is of the small size.
    pub is_small: bool,
}

impl Tooltip {
    pub fn new(label: impl Into<SharedString>, side: Side) -> Self {
        Self {
            label: label.into(),
            shortcut: None,
            side,
            delay: DELAY,
            is_small: false,
        }
    }

    #[must_use]
    pub fn small(self) -> Self {
        Self {
            is_small: true,
            ..self
        }
    }

    pub fn shortcut(self, shortcut: impl Into<KeyHint>) -> Self {
        Self {
            shortcut: Some(shortcut.into()),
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
    /// How wide it can get.
    pub most: Pixels,
    pub content: AnyElement,
}

enum Hint {
    Tooltip(Tooltip),
    Details(Details),
    /// Tells what nothing else tells, so a finger can open it too.
    Info(AnyElement),
}

impl Hint {
    /// What only repeats something is left out where nothing can rest over a button.
    const fn opens_on_press(&self) -> bool {
        matches!(self, Self::Info(_))
    }

    fn delay(&self) -> Duration {
        match self {
            Self::Tooltip(tooltip) => tooltip.delay,
            Self::Details(details) => details.delay,
            Self::Info(_) => Duration::ZERO,
        }
    }

    fn spot(&self) -> Spot {
        let distance = px(8.);
        match self {
            Self::Tooltip(tooltip) => Spot::centered(tooltip.side, distance),
            Self::Details(details) => Spot::centered(details.side, distance),
            Self::Info(_) => Spot {
                align: Align::Start,
                ..Spot::centered(Side::Top, distance)
            },
        }
    }

    fn draw(self, name: Name, window: &Window, cx: &App) -> Stateful<Div> {
        match self {
            Self::Tooltip(tooltip) => tooltip.draw(name, window, cx),
            Self::Details(details) => {
                tooltip(name, details.most, cx.theme()).child(details.content)
            }
            Self::Info(content) => tooltip(name, MOST, cx.theme()).child(content),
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

    pub(crate) fn draw(self, theme: &Theme) -> Option<Div> {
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

pub(crate) enum Stage {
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

    pub(crate) fn enter(&mut self, delay: Duration, cx: &mut Context<Self>) {
        *self = if delay.is_zero() {
            Self::Shown
        } else {
            Self::Waiting {
                _show: Self::change_after(delay, || Self::Shown, cx),
            }
        };
        cx.notify();
    }

    /// Whether it can be seen, and then whether it is leaving.
    pub(crate) fn shown(&self) -> Option<bool> {
        match self {
            Self::Hidden | Self::Waiting { .. } => None,
            Self::Shown => Some(false),
            Self::Leaving { .. } => Some(true),
        }
    }

    pub(crate) fn leave(&mut self, cx: &mut Context<Self>) {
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

/// The control that got the focus last.
struct Latest(WeakFocusHandle);

impl Global for Latest {}

/// Whether the focus is on a control, and not on something to read or to type in. Ask this only
/// after everything has heard that the focus moved.
pub fn has_focus(window: &Window, cx: &App) -> bool {
    let latest = cx.try_global::<Latest>();
    let latest = latest.and_then(|latest| latest.0.upgrade());
    latest.is_some_and(|control| control.is_focused(window))
}

/// The control that the right button was pressed on last, and where in the window.
struct Asked(WeakFocusHandle, Point<Pixels>);

impl Global for Asked {}

/// The control of which somebody opens the menu now, with the right button at this place.
pub(crate) fn asked_at(place: Point<Pixels>, cx: &App) -> Option<FocusHandle> {
    let Asked(control, at) = cx.try_global::<Asked>()?;
    (*at == place).then(|| control.upgrade()).flatten()
}

struct State {
    focus: FocusHandle,
    /// The keyboard went here, and not the mouse.
    has_keyboard: bool,
    /// It was pressed since the mouse came. Then its tooltip has done its work.
    was_pressed: bool,
    stage: Entity<Stage>,
    heard: Option<Focused>,
    /// Where the button was when its tooltip came.
    anchor: Option<Bounds<Pixels>>,
    _focused: [Subscription; 2],
}

impl State {
    fn new(focus: Option<FocusHandle>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = focus.unwrap_or_else(|| cx.focus_handle());
        let focus = focus.tab_index(0).tab_stop(true);
        let stage = cx.new(|_| Stage::Hidden);
        Self {
            // They run while the window draws, when a change would not be noticed.
            _focused: [
                cx.on_focus(&focus, window, |state: &mut Self, window, cx| {
                    cx.set_global(Latest(state.focus.downgrade()));
                    cx.defer_in(window, |state, window, cx| {
                        state.has_keyboard = window.last_input_was_keyboard();
                        if state.has_keyboard {
                            state.stage.update(cx, Stage::show);
                            state.tell(window, cx);
                        }
                        cx.notify();
                    });
                }),
                cx.on_blur(&focus, window, |_, window, cx| {
                    cx.defer_in(window, |state, window, cx| {
                        if std::mem::take(&mut state.has_keyboard) {
                            state.tell(window, cx);
                        }
                        state.stage.update(cx, Stage::leave);
                        cx.notify();
                    });
                }),
            ],
            focus,
            has_keyboard: false,
            was_pressed: false,
            stage,
            anchor: None,
            heard: None,
        }
    }

    fn tell(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(heard) = &self.heard {
            heard(self.has_keyboard, window, cx);
        }
    }

    fn press(&mut self, cx: &mut Context<Self>) {
        self.was_pressed = true;
        self.close(cx);
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        self.stage.update(cx, Stage::show);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.stage.update(cx, Stage::leave);
    }

    /// Its tooltip does not follow a button that scrolls away, except while the keyboard is there.
    fn look_at(&mut self, anchor: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.stage.read(cx).shown() != Some(false) {
            self.anchor = None;
        } else if *self.anchor.get_or_insert(anchor) != anchor && !self.has_keyboard {
            let own = cx.weak_entity();
            cx.defer(move |cx| {
                // The button may be gone by then.
                let _ = own.update(cx, Self::close);
            });
        }
    }

    fn hover(&mut self, hovered: bool, delay: Duration, cx: &mut Context<Self>) {
        // GPUI also tells this after a press, when the mouse was here all the time.
        if hovered && self.was_pressed {
            return;
        }
        self.was_pressed = false;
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
    /// What it shares with the control that takes its place, or its own name.
    place: Name,
    button: Stateful<Div>,
    ring: Ring,
    hint: Option<Hint>,
    is_disabled: bool,
    focus: Option<FocusHandle>,
    takes_focus: bool,
    focused: Option<Focused>,
}

impl Control {
    pub fn new(name: Name, button: Stateful<Div>, ring: Ring) -> Self {
        Self {
            place: name.clone(),
            name,
            button,
            ring,
            hint: None,
            is_disabled: false,
            focus: None,
            takes_focus: false,
            focused: None,
        }
    }

    /// For an owner that has to know when the keyboard is on it. It has to be the same one each time.
    pub fn focus_handle(mut self, focus: FocusHandle) -> Self {
        self.focus = Some(focus);
        self
    }

    /// The mouse gives it the focus too, even if the button keeps the press from what is behind it. For
    /// one that opens something: once that closes, the keyboard is here again.
    #[must_use]
    pub const fn takes_focus(mut self) -> Self {
        self.takes_focus = true;
        self
    }

    /// Hears when the keyboard comes to it and when it goes on. The mouse does not count.
    #[must_use]
    pub fn on_keyboard(mut self, heard: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.focused = Some(Rc::new(heard));
        self
    }

    /// It is pale, and a press does nothing. Set this before what a press does.
    pub fn disabled(self, is_disabled: bool) -> Self {
        let mut control = self.inert(is_disabled);
        if is_disabled {
            control.button = control.button.opacity(PALE);
        }
        control
    }

    /// Like [`Self::disabled`], for one that is drawn pale already.
    pub const fn inert(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self
    }

    /// What a screen reader says, if that is more than what is written on it.
    pub fn says(mut self, label: impl Into<SharedString>) -> Self {
        self.button = self.button.aria_label(label);
        self
    }

    /// When a press puts another control of the same place here, that one keeps the focus, and its
    /// tooltip waits until the mouse comes again.
    pub fn in_place(mut self, place: Name) -> Self {
        self.place = place;
        self
    }

    /// Tells screen readers whether what it opens is open.
    #[must_use]
    pub fn expanded(mut self, is_expanded: bool) -> Self {
        self.button = self.button.aria_expanded(is_expanded);
        self
    }

    /// What a screen reader calls it, if its text says less.
    #[must_use]
    pub fn labelled(mut self, label: impl Into<SharedString>) -> Self {
        self.button = self.button.aria_label(label);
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

    /// A tooltip that a press opens where nothing can rest over the button.
    pub(crate) fn info(mut self, content: impl IntoElement) -> Self {
        self.hint = Some(Hint::Info(content.into_any_element()));
        self
    }

    /// As under a mouse, for what is on or open.
    #[must_use]
    pub fn highlighted(mut self, is_highlighted: bool, theme: &Theme) -> Self {
        if is_highlighted {
            self.button = self.button.bg(theme.colors.interaction_highlight);
        }
        self
    }

    /// Can't be seen, except while it has the focus.
    pub(crate) fn hidden(mut self) -> Self {
        self.button = self.button.opacity(0.).focus(|style| style.opacity(1.));
        self
    }

    pub fn on_click(mut self, press: Press) -> Self {
        if !self.is_disabled {
            self.button = self.button.on_click(press);
        }
        self
    }
}

impl Control {
    /// Hears a key that is not a shortcut while the keyboard is here, before it is a press.
    #[must_use]
    pub fn on_key(
        mut self,
        heard: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.button = self.button.capture_key_down(heard);
        self
    }
}

impl ParentElement for Control {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.button.extend(elements);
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
            place,
            button,
            ring,
            hint,
            is_disabled,
            focus,
            takes_focus,
            focused,
        } = self;
        // A finger does not rest over anything, and Paseo treats a narrow window alike.
        let is_finger = Pointer::of(cx).is_finger();
        let presses = is_finger || is_compact(window);
        let hint = hint.filter(|hint| !presses || hint.opens_on_press());
        let id = Name::of(place.as_str(), "control").shared();
        let state = window.use_keyed_state(id, cx, |window, cx| State::new(focus, window, cx));
        state.update(cx, |state, _| state.heard = focused);
        let State {
            focus,
            has_keyboard,
            stage,
            ..
        } = state.read(cx);
        let ring = has_keyboard.then(|| ring.draw(cx.theme())).flatten();
        let mut button = button.relative();
        let cursor = button.style().mouse_cursor;
        let button = if !is_disabled {
            let (own, asked) = (focus.clone(), focus.downgrade());
            let cursor = cursor.unwrap_or(CursorStyle::PointingHand);
            let button = button.track_focus(focus).cursor(cursor).children(ring);
            // Of controls in one another, the innermost gets it, as in a browser. It hears of the press first.
            let button = button.capture_any_mouse_down(|_, _, cx| {
                if cx.has_global::<Asked>() {
                    cx.remove_global::<Asked>();
                }
            });
            let button = button.on_mouse_down(MouseButton::Right, move |event, _, cx| {
                if !cx.has_global::<Asked>() {
                    cx.set_global(Asked(asked.clone(), event.position));
                }
            });
            // A press gives it the focus at once, but `on_focus` comes only when the window draws.
            button.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.set_global(Latest(own.downgrade()));
                if takes_focus {
                    own.focus(window, cx);
                }
            })
        } else if focus.is_focused(window) {
            // As in a browser, it stays there. The keys still go to what is around it.
            button.track_focus(focus)
        } else {
            button
        };
        let Some(hint) = hint else {
            // It must not come back when the window is wide again.
            stage.clone().update(cx, |stage, _| *stage = Stage::Hidden);
            return button;
        };
        let leaving = stage.read(cx).shown();
        let name = Name::of(name.as_str(), "tooltip");
        let (spot, delay) = (hint.spot(), hint.delay());
        let [hovered, pressed, left, seen] = [(); 4].map(|()| state.clone());
        let button = button
            .when(!is_finger, |button| {
                button.on_hover(move |is_over, _, cx| {
                    hovered.update(cx, |state, cx| state.hover(*is_over, delay, cx));
                })
            })
            .on_click(move |_, _, cx| {
                let press = if presses { State::open } else { State::press };
                pressed.update(cx, press);
            });
        let Some(leaving) = leaving else {
            return button;
        };
        let make = move |anchor, window: &mut Window, cx: &mut App| {
            seen.update(cx, |state, cx| state.look_at(anchor, cx));
            faded(hint.draw(name, window, cx), leaving).into_any_element()
        };
        if presses && IS_NATIVE && !leaving {
            // A press anywhere only closes it, also one on the button.
            let behind = backdrop(Name::new("tooltip-dismiss"), move |_, cx| {
                left.update(cx, State::close);
            });
            return button.child(over(spot, behind, make));
        }
        button
            .when(presses, |button| {
                button.on_mouse_down_out(move |_, _, cx| left.update(cx, State::close))
            })
            .child(beside_made(spot, make))
    }
}

/// Lies over something that hears the mouse and the keyboard by itself, and only adds a tooltip to it.
#[derive(IntoElement)]
pub(crate) struct Tipped {
    name: Name,
    tooltip: Tooltip,
    distance: Pixels,
}

impl Tipped {
    pub(crate) const fn new(name: Name, tooltip: Tooltip, distance: Pixels) -> Self {
        Self {
            name,
            tooltip,
            distance,
        }
    }
}

impl RenderOnce for Tipped {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let name = Name::of(self.name.as_str(), "tooltip");
        let place = div().id(name.shared()).absolute().inset_0();
        if Pointer::of(cx).is_finger() {
            return place;
        }
        let id = Name::of(name.as_str(), "stage").shared();
        let stage = window.use_keyed_state(id, cx, |_, _| Stage::Hidden);
        let leaving = stage.read(cx).shown();
        let (side, delay) = (self.tooltip.side, self.tooltip.delay);
        place
            .on_hover(move |is_over, _, cx| {
                stage.update(cx, |stage, cx| match is_over {
                    true => stage.enter(delay, cx),
                    false => stage.leave(cx),
                });
            })
            .when_some(leaving, |place, leaving| {
                let tooltip = self.tooltip.draw(name, window, cx);
                place.child(beside(side, self.distance, faded(tooltip, leaving)))
            })
    }
}

impl Tooltip {
    fn draw(self, name: Name, window: &Window, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let (line, small_line) = lines(window);
        let (size, line) = if self.is_small {
            (theme.font_sizes.sm, small_line)
        } else {
            (theme.font_sizes.base, line)
        };
        tooltip(name, MOST, theme)
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_size(size)
                    .line_height(line)
                    .text_color(theme.colors.popover_foreground)
                    .child(self.label),
            )
            .children(
                self.shortcut
                    .and_then(|shortcut| shortcut.draw(small_line, cx)),
            )
    }
}

/// The box of a tooltip.
pub(crate) fn tooltip(name: Name, most: Pixels, theme: &Theme) -> Stateful<Div> {
    card(name, theme)
        .role(Role::Tooltip)
        .max_w(most)
        .px_2()
        .py_1()
}

/// What floats beside something while the mouse is on that.
pub(crate) fn card(name: Name, theme: &Theme) -> Stateful<Div> {
    let shadow = theme.shadows.md;
    div()
        .named(name)
        .rounded(radius::XL)
        .border_1()
        .border_color(theme.colors.border_accent)
        .bg(theme.colors.popover)
        .shadow(vec![shadow.cast()])
}

pub(crate) fn faded(tooltip: Stateful<Div>, is_leaving: bool) -> impl IntoElement {
    let fade = if is_leaving { "leaving" } else { "coming" };
    tooltip.with_animation(fade, Animation::new(FADE), move |tooltip, part| {
        tooltip.opacity(if is_leaving { 1. - part } else { part })
    })
}
