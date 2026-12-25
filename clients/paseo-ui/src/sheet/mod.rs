//! What comes over everything else until the user is done with it: a dialog in the middle of a wide
//! window, and a sheet from the bottom of a phone.

mod drag;
mod motion;

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight,
    KeyBinding, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Role, ScrollEvent, ScrollHandle,
    ScrollSource, SharedString, Stateful, Subscription, TouchPhase, Window, actions, canvas, div,
    px, relative,
};

use crate::button::{Place, icon_button};
use crate::control::{Press, Tooltip};
use crate::floating::Side;
use crate::font::lines;
use crate::icon::Icon;
use crate::layout::{Sizing, Viewport};
use crate::names::{self, Name, Named};
use crate::pointer::Pointer;
use crate::shell::{FocusNext, FocusPrevious, ToggleSidebar, end_momentum, viewport};
use crate::slide::{ease, ease_out};
use crate::theme::{ActiveTheme, radius};
use drag::{Drag, Stops};
use motion::Glide;

actions!(sheet, [CloseSheet]);

const CONTEXT: &str = "Sheet";
const FADE: Duration = Duration::from_millis(160);
/// The most of a wide window that a dialog takes.
const WIDTH: Pixels = px(520.);
const HEIGHT: f32 = 0.85;
const HANDLE: Pixels = px(24.);
/// The same in every theme.
const HANDLE_COLOR: u32 = 0x52_52_5b;

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseSheet, Some(CONTEXT))]);
}

/// What is in a sheet. It emits [`Done`] when it needs the sheet no longer.
pub trait Filling: EventEmitter<Done> + Sized + 'static {
    /// How much of a phone the sheet covers at first, and at most.
    const COVERS: [f32; 2] = [0.65, 0.9];

    fn title(&self) -> SharedString;

    /// What scrolls between the title and the footer.
    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement;

    /// The row of buttons at the bottom.
    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement;

    /// Whether the user may close it now.
    fn may_close(&self) -> bool {
        true
    }
}

/// The filling needs its sheet no longer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Done;

/// The sheet has left the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Gone;

/// How a sheet looks. A window can change from one to the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Dialog,
    Sheet,
}

pub(crate) struct Sheet<F> {
    name: Name,
    filling: Entity<F>,
    is_leaving: bool,
    /// Since it came, or since it began to leave.
    age: Duration,
    looked_at: Duration,
    /// The time since it came.
    clock: Box<dyn Fn(&App) -> Duration>,
    /// Where it is on a phone. None before it was drawn there.
    glide: Option<Glide>,
    drag: Option<Drag>,
    /// The mouse holds the sheet, and was last here.
    mouse_at: Option<Pixels>,
    /// Where it goes back to when the keyboard of the phone leaves.
    before_keyboard: Option<f32>,
    scroll: ScrollHandle,
    is_new: bool,
    focus: FocusHandle,
    focus_before: Option<FocusHandle>,
    _filling: [Subscription; 2],
}

impl<F: Filling> EventEmitter<Gone> for Sheet<F> {}

impl<F: Filling> Sheet<F> {
    pub(crate) fn new(
        name: Name,
        filling: Entity<F>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let opened = cx.background_executor().now();
        let focus_before = window.focused(cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            name,
            is_leaving: false,
            age: Duration::ZERO,
            looked_at: Duration::ZERO,
            clock: Box::new(move |cx| cx.background_executor().now() - opened),
            glide: None,
            drag: None,
            mouse_at: None,
            before_keyboard: None,
            scroll: ScrollHandle::new(),
            is_new: true,
            focus,
            focus_before,
            _filling: [
                cx.observe(&filling, |_, _, cx| cx.notify()),
                cx.subscribe_in(&filling, window, |sheet, _, Done, window, cx| {
                    sheet.leave(window, cx);
                }),
            ],
            filling,
        }
    }

    pub(crate) const fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// The user wants to be done with it.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.filling.read(cx).may_close() {
            self.leave(window, cx);
        }
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_leaving {
            return;
        }
        self.is_leaving = true;
        // One that turns around while it still comes is not fully there.
        self.age = FADE.saturating_sub(self.age);
        self.looked_at = (self.clock)(cx);
        self.drag = None;
        self.mouse_at = None;
        if let Some(glide) = &mut self.glide {
            *glide = glide.to(viewport(window).height);
        }
        if let Some(before) = self.focus_before.take() {
            window.focus(&before, cx);
        }
        cx.notify();
    }

    fn move_on(&mut self, window: &Window, cx: &mut Context<Self>) -> Shape {
        let now = (self.clock)(cx);
        let time = now.saturating_sub(self.looked_at);
        self.looked_at = now;
        self.age = (self.age + time).min(FADE);
        let viewport = viewport(window);
        let shape = if viewport.is_compact() {
            Shape::Sheet
        } else {
            Shape::Dialog
        };
        let is_moving = match shape {
            Shape::Dialog => {
                self.glide = None;
                self.drag = None;
                self.mouse_at = None;
                self.age < FADE
            }
            Shape::Sheet => {
                let stops = Stops::new(F::COVERS, viewport.height);
                self.follow_keyboard(&stops, window);
                let is_held = self.drag.as_ref().is_some_and(Drag::is_followed);
                let glide = self.glide.map_or_else(
                    || Glide::at(stops.closed).to(stops.low),
                    |glide| if is_held { glide } else { glide.after(time) },
                );
                // The window changed its height.
                let goal = glide.goal();
                let rests = [stops.high, stops.low, stops.closed].contains(&goal);
                let glide = if rests || is_held {
                    glide
                } else {
                    glide.to(stops.nearest(goal, 0.))
                };
                self.glide = Some(glide);
                glide.is_moving() && !is_held
            }
        };
        if is_moving {
            window.request_animation_frame();
        } else if self.is_leaving {
            cx.emit(Gone);
        }
        shape
    }

    /// Makes room for the keyboard of the phone, and gives it back.
    fn follow_keyboard(&mut self, stops: &Stops, window: &Window) {
        let has_keyboard = window.insets().ime.bottom > px(0.);
        let Some(glide) = self.glide.as_mut().filter(|_| !self.is_leaving) else {
            return;
        };
        match (has_keyboard, self.before_keyboard) {
            (true, None) => {
                self.before_keyboard = Some(glide.goal());
                *glide = glide.to(stops.high);
            }
            (false, Some(before)) => {
                self.before_keyboard = None;
                *glide = glide.to(before);
            }
            (true, Some(_)) | (false, None) => {}
        }
    }

    /// A finger or the mouse moved down by so much. Whether the sheet follows it.
    fn drag(&mut self, by: f32, window: &Window, cx: &mut Context<Self>) -> bool {
        let stops = Stops::new(F::COVERS, viewport(window).height);
        let now = (self.clock)(cx);
        let (Some(drag), Some(glide)) = (&mut self.drag, &mut self.glide) else {
            return false;
        };
        let Some(place) = drag.step(by, now, glide.place(), &stops) else {
            return false;
        };
        *glide = Glide::at(place);
        cx.notify();
        true
    }

    /// Lets the sheet go where it was thrown. Whether it followed before.
    fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.drag.take().filter(Drag::is_followed) else {
            return false;
        };
        let Some(glide) = &mut self.glide else {
            return false;
        };
        let stops = Stops::new(F::COVERS, viewport(window).height);
        let now = (self.clock)(cx);
        let (place, speed) = (glide.place(), drag.speed(now));
        let goal = stops.nearest(place, speed);
        let closes = goal == stops.closed;
        let may_close = self.filling.read(cx).may_close();
        let goal = if closes && !may_close {
            stops.low
        } else {
            goal
        };
        *glide = glide.thrown(place, speed, goal);
        self.looked_at = now;
        if closes && may_close {
            self.leave(window, cx);
        }
        // It began on the way to another place than the one from before the keyboard.
        if self.before_keyboard.is_some() {
            self.before_keyboard = Some(goal);
        }
        cx.notify();
        true
    }

    fn pan(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if event.source != ScrollSource::Touch || self.is_leaving {
            return false;
        }
        let Some(glide) = self.glide else {
            return false;
        };
        let by = f32::from(event.delta.pixel_delta(px(1.)).y);
        match event.touch_phase {
            TouchPhase::Started => {
                let is_on_it = f32::from(event.position.y) >= glide.place();
                // At the top it is the content that moves, until it is at its own top.
                let stops = Stops::new(F::COVERS, viewport(window).height);
                let is_highest = glide.place() <= stops.high + 0.5;
                let can_scroll = self.scroll.max_offset().y > px(0.);
                let is_at_top = self.scroll.offset().y >= px(0.);
                let scrolls = is_highest && can_scroll && (!is_at_top || by < 0.);
                self.drag = (is_on_it && !scrolls).then(Drag::new);
                // What it is told first is part of the way.
                self.drag(by, window, cx)
            }
            TouchPhase::Moved => {
                self.drag(by, window, cx);
                // The content below must not scroll while the sheet still decides.
                self.drag.is_some()
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let followed = self.release(window, cx);
                if followed {
                    window.defer(cx, end_momentum);
                }
                followed
            }
        }
    }

    /// Sees fingers and the mouse before anything in the sheet does, as long as it comes first.
    fn follow_fingers(cx: &Context<Self>) -> impl IntoElement {
        let sheet = cx.entity();
        canvas(
            |_, _, _| (),
            move |_: Bounds<Pixels>, (), window, cx| {
                let finger = sheet.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase.capture()
                        && finger.update(cx, |sheet, cx| sheet.pan(event, window, cx))
                    {
                        cx.stop_propagation();
                    }
                });
                let mouse = sheet.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.capture() {
                        return;
                    }
                    let moved = mouse.update(cx, |sheet, cx| {
                        let last = sheet.mouse_at?;
                        let at = event.position.y;
                        sheet.mouse_at = Some(at);
                        Some(sheet.drag((at - last).into(), window, cx))
                    });
                    if moved == Some(true) {
                        cx.stop_propagation();
                    }
                });
                let released = sheet.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    let followed = phase.capture()
                        && released.update(cx, |sheet, cx| {
                            sheet.mouse_at.take().is_some() && sheet.release(window, cx)
                        });
                    // It was no click then.
                    if followed {
                        cx.stop_propagation();
                    }
                });
                // The places of the tab key are known once this has been drawn.
                if sheet.read(cx).is_new {
                    window.defer(cx, move |window, cx| {
                        sheet.update(cx, |sheet, cx| sheet.focus_first(window, cx));
                    });
                }
            },
        )
        .absolute()
        .size_0()
    }

    /// A dialog puts the keyboard on its first button. On a phone it stays where it was.
    fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.is_new) && self.glide.is_none() && self.focus.is_focused(window)
        {
            self.focus_beside(false, window, cx);
        }
    }

    /// Goes to what is next in the sheet, and never leaves it.
    fn focus_beside(&self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let start = window.focused(cx);
        let mut first = None;
        loop {
            if backwards {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            let here = window.focused(cx);
            if here != start && self.focus.contains_focused(window, cx) {
                return;
            }
            // Nothing else is in the sheet.
            if here == start || here == first {
                break;
            }
            first = first.or(here);
        }
        if let Some(start) = start {
            window.focus(&start, cx);
        }
    }

    fn press_close(cx: &Context<Self>) -> Press {
        Box::new(cx.listener(|sheet, _, window, cx| sheet.close(window, cx)))
    }

    /// The title, with the button that closes the sheet.
    fn header(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        // Its icon is where the content ends, so the button goes beyond that.
        let hang = -(Place::Sheet.size(sizing) - Place::Sheet.glyph(sizing)) / 2.;
        let named = (names::SHEET_CLOSE, "Close");
        let muted = theme.colors.foreground_muted;
        let close = icon_button(named, Icon::X, muted, Place::Sheet, sizing, theme)
            .tooltip(Tooltip::new("Close", Side::Bottom))
            .on_click(Self::press_close(cx));
        div()
            .flex_none()
            .h(px(65.))
            .px_6()
            .border_b_1()
            .border_color(theme.colors.border)
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(size)
                    .line_height(lines(window).0)
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.filling.read(cx).title()),
            )
            .child(div().flex_none().my(hang).mr(hang).child(close))
    }

    /// The title, the content and the footer.
    fn parts(
        &self,
        card: Stateful<Div>,
        shape: Shape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let sizing = sizing(window, cx);
        let header = self.header(sizing, window, cx);
        let (body, footer) = self.filling.update(cx, |filling, cx| {
            let body = filling.body(sizing, window, cx).into_any_element();
            let footer = filling.footer(sizing, window, cx).into_any_element();
            (body, footer)
        });
        let theme = cx.theme();
        card.flex()
            .flex_col()
            .overflow_hidden()
            .bg(theme.colors.surface0)
            .child(header)
            .child(
                div()
                    .id("sheet-body")
                    .flex_grow(if shape == Shape::Sheet { 1. } else { 0. })
                    .flex_shrink(1.)
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(div().p_6().flex().flex_col().gap_4().child(body)),
            )
            .child(
                div()
                    .flex_none()
                    .px_6()
                    .py_3()
                    .border_t_1()
                    .border_color(theme.colors.border)
                    .child(footer),
            )
    }

    fn backdrop(&self, color: gpui::Hsla, cx: &Context<Self>) -> impl IntoElement {
        div()
            .named(Name::of(self.name.as_str(), "backdrop"))
            .absolute()
            .size_full()
            .bg(color)
            .on_click(Self::press_close(cx))
    }

    fn card(&self) -> Stateful<Div> {
        div().named(Name::of(self.name.as_str(), "card"))
    }

    fn dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let part = self.age.as_secs_f32() / FADE.as_secs_f32();
        let opacity = if self.is_leaving {
            1. - ease(part)
        } else {
            ease_out(part)
        };
        let card = self
            .card()
            .w_full()
            .max_w(WIDTH)
            .max_h(relative(HEIGHT))
            .flex_shrink(1.)
            .min_h_0()
            .occlude()
            .rounded(radius::XL)
            .border_1()
            .border_color(cx.theme().colors.border_accent);
        let card = self.parts(card, Shape::Dialog, window, cx);
        div()
            .size_full()
            .opacity(opacity)
            .child(self.backdrop(gpui::black().opacity(0.55), cx))
            .child(
                div()
                    .absolute()
                    .size_full()
                    .p_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(card),
            )
            .into_any_element()
    }

    fn sheet(&self, glide: Glide, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Viewport {
            height, safe_area, ..
        } = viewport(window);
        let stops = Stops::new(F::COVERS, height);
        let place = glide.place();
        let shown = ((height - place) / (height - stops.low)).clamp(0., 1.);
        let keyboard = f32::from(window.insets().ime.bottom);
        let card = self
            .card()
            .absolute()
            .top(px(place))
            .left_0()
            .w_full()
            // On its way out it keeps its height.
            .h(px(height - place.min(stops.low)))
            .pb(px(safe_area.bottom.max(keyboard)))
            .occlude()
            .rounded_t(radius::XL2)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|sheet, event: &gpui::MouseDownEvent, _, _| {
                    if !sheet.is_leaving {
                        sheet.mouse_at = Some(event.position.y);
                        sheet.drag = Some(Drag::new());
                    }
                }),
            )
            .child(handle());
        let card = self.parts(card, Shape::Sheet, window, cx);
        div()
            .size_full()
            .child(self.backdrop(gpui::black().opacity(0.45 * shown), cx))
            .child(card)
            .into_any_element()
    }
}

/// The bar by which a finger moves the sheet.
fn handle() -> impl IntoElement {
    div()
        .named(names::SHEET_HANDLE)
        .flex_none()
        .h(HANDLE)
        .w_full()
        .pt(px(10.))
        .flex()
        .justify_center()
        .child(
            div()
                .w(relative(0.075))
                .h(px(4.))
                .rounded(radius::BASE)
                .bg(gpui::rgb(HANDLE_COLOR)),
        )
}

fn sizing(window: &Window, cx: &App) -> Sizing {
    if viewport(window).is_compact() || Pointer::of(cx).is_finger() {
        Sizing::Touch
    } else {
        Sizing::Pointer
    }
}

impl<F: Filling> Render for Sheet<F> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shape = self.move_on(window, cx);
        let content = match (shape, self.glide) {
            (Shape::Sheet, Some(glide)) => self.sheet(glide, window, cx),
            _ => self.dialog(window, cx),
        };
        div()
            .named(self.name.clone())
            .role(Role::Dialog)
            .aria_label(self.filling.read(cx).title())
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_action(cx.listener(|sheet, _: &CloseSheet, window, cx| sheet.close(window, cx)))
            .on_action(cx.listener(|sheet, _: &FocusNext, window, cx| {
                sheet.focus_beside(false, window, cx);
            }))
            .on_action(cx.listener(|sheet, _: &FocusPrevious, window, cx| {
                sheet.focus_beside(true, window, cx);
            }))
            // What is behind it stays as it is.
            .on_action(|_: &ToggleSidebar, _, _| {})
            .child(Self::follow_fingers(cx))
            .child(content)
    }
}
