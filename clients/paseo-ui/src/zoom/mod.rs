//! A picture that fills its area, and that can be made larger and moved.

mod place;

use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Corners, CursorStyle, DevicePixels,
    DispatchPhase, Div, Entity, FocusHandle, Hitbox, HitboxBehavior, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Point, ScrollEvent,
    SharedString, Size, Stateful, Task, TouchDragEvent, TouchPhase, Window, canvas, div, px,
};

use self::place::{LEAST_SCALE, Look, MOST_SCALE, Stage, turned};
use crate::button::{Place, icon_button};
use crate::content::Bitmap;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::pointer::{Pointer, sizing};
use crate::theme::{ActiveTheme, Theme, radius};

pub const TOOLBAR: Name = Name::new("zoomable-viewport-toolbar");
/// These have only labels in Paseo.
pub const LARGER: Name = Name::new("zoom-in");
pub const SMALLER: Name = Name::new("zoom-out");
pub const RESET: Name = Name::new("zoom-reset");

/// Two taps of a finger belong together.
const TWICE: Duration = Duration::from_millis(500);
/// The finger has moved the picture, and not tapped it, after this.
const STILL: f64 = 3.;
const STEP_UP: f32 = 1.25;
const STEP_DOWN: f32 = 0.8;
/// How far apart the notches of a wheel are.
const LINE: Pixels = px(40.);
/// A drawing is not made sharper than this, because that would take long and much memory.
const SHARPEST: f32 = 4096.;

/// It fills its parent.
pub struct Zoom {
    name: Name,
    label: Option<SharedString>,
    bitmap: Arc<Bitmap>,
    /// The time since this is there.
    clock: Box<dyn Fn(&App) -> Duration>,
    /// When the picture was seen first.
    since: Duration,
    /// The wait for the next change of a moving picture.
    motion: Option<Task<()>>,
    focus: FocusHandle,
    look: Look,
    /// As it was drawn last.
    area: Option<Size<Pixels>>,
    drag: Option<Drag>,
    tapped: Option<Duration>,
    is_hovered: bool,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    from: Point<Pixels>,
    look: Look,
    has_moved: bool,
}

impl Zoom {
    pub fn new(name: Name, bitmap: Arc<Bitmap>, cx: &mut Context<Self>) -> Self {
        let start = cx.background_executor().now();
        Self {
            name,
            label: None,
            bitmap,
            clock: Box::new(move |cx| cx.background_executor().now() - start),
            since: Duration::ZERO,
            motion: None,
            focus: cx.focus_handle(),
            look: Look::FIRST,
            area: None,
            drag: None,
            tapped: None,
            is_hovered: false,
        }
    }

    /// What it is for somebody who can't see it.
    #[must_use]
    pub fn labeled(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Shows another picture. If it has the same form, people go on looking at the same part.
    pub fn set_bitmap(&mut self, bitmap: Arc<Bitmap>, cx: &mut Context<Self>) {
        if self.bitmap.aspect() != bitmap.aspect() {
            self.look = Look::FIRST;
            self.drag = None;
        }
        self.bitmap = bitmap;
        self.since = (self.clock)(cx);
        self.motion = None;
        cx.notify();
    }

    /// How much larger it is than at first.
    pub fn scale(&self) -> f32 {
        self.look.scale
    }

    fn stage(&self) -> Option<Stage> {
        Some(Stage::new(self.area?, self.bitmap.aspect()))
    }

    fn change(&mut self, change: impl FnOnce(&Stage, Look) -> Look, cx: &mut Context<Self>) {
        if let Some(stage) = self.stage() {
            self.look = change(&stage, self.look);
            cx.notify();
        }
    }

    fn press(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag = Some(Drag {
            from: at,
            look: self.look,
            has_moved: false,
        });
        cx.notify();
    }

    fn pull(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let stage = self.stage();
        if let Some((drag, stage)) = self.drag.as_mut().zip(stage) {
            let by = to - drag.from;
            drag.has_moved |= by.magnitude() > STILL;
            self.look = stage.moved(drag.look, by);
            cx.notify();
        }
    }

    fn let_go(&mut self, is_second: bool, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            if is_second && !drag.has_moved {
                self.look = Look::FIRST;
            }
            cx.notify();
        }
    }

    /// A finger has no second click of its own.
    fn lift(&mut self, cx: &mut Context<Self>) {
        let now = (self.clock)(cx);
        let is_tap = self.drag.is_some_and(|drag| !drag.has_moved);
        let before = std::mem::replace(&mut self.tapped, is_tap.then_some(now));
        let is_second = before.is_some_and(|before| now - before < TWICE);
        self.let_go(is_second, cx);
    }

    /// Goes back to the start if the area has another size now.
    fn lay_out(&mut self, area: Size<Pixels>) -> Stage {
        if self.area.is_some_and(|before| before != area) {
            self.look = Look::FIRST;
            self.drag = None;
        }
        self.area = Some(area);
        Stage::new(area, self.bitmap.aspect())
    }

    /// Draws it again when a moving picture changes.
    fn wait(&mut self, rest: Duration, cx: &mut Context<Self>) {
        let timer = cx.background_executor().timer(rest);
        self.motion.get_or_insert_with(|| {
            cx.spawn(async move |zoom, cx| {
                timer.await;
                // It may be gone by then.
                let _ = zoom.update(cx, |zoom, cx| {
                    zoom.motion = None;
                    cx.notify();
                });
            })
        });
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let frame = self.bitmap.frame((self.clock)(cx) - self.since);
        if let Some((_, rest)) = frame {
            self.wait(rest, cx);
        }
        let scale = window.scale_factor();
        let pixels = bounds.size.map(|length| f32::from(length) * scale);
        let most = SHARPEST / pixels.width.max(pixels.height).max(1.);
        let pixels = pixels.map(|length| DevicePixels((length * most.min(1.)).round() as i32));
        // One that can't be painted is left out.
        let _ = window.paint_image(
            bounds,
            bounds,
            Corners::default(),
            self.bitmap.at(pixels),
            frame.map_or(0, |(frame, _)| frame),
            false,
        );
    }

    fn canvas(cx: &Context<Self>) -> impl IntoElement + use<> {
        let own = cx.entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                hear(&own, &hitbox, window);
                own.update(cx, |own, cx| {
                    let stage = own.lay_out(bounds.size);
                    let cursor = match (stage.can_move(own.look.scale), own.drag) {
                        (false, _) => CursorStyle::Arrow,
                        (true, None) => CursorStyle::OpenHand,
                        (true, Some(_)) => CursorStyle::ClosedHand,
                    };
                    window.set_cursor_style(cursor, &hitbox);
                    let mut picture = stage.picture(own.look);
                    picture.origin += bounds.origin;
                    own.paint(picture, window, cx);
                });
            },
        )
        .absolute()
        .size_full()
    }

    fn toolbar(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        type Do = fn(&Stage, Look) -> Look;
        let scale = self.look.scale;
        let (theme, sizing) = (cx.theme(), sizing(window, cx));
        let button = |named: (Name, &'static str), icon, is_disabled, act: Do| -> AnyElement {
            if is_disabled {
                return pale(named, icon, sizing, theme).into_any_element();
            }
            let color = theme.colors.foreground_muted;
            let press = cx.listener(move |own, _: &ClickEvent, _, cx| own.change(act, cx));
            icon_button(named, icon, color, Place::Picture, sizing, theme)
                .on_click(Box::new(press))
                .into_any_element()
        };
        // They stay for a finger and for the keyboard.
        let is_shown = self.is_hovered
            || Pointer::of(cx).is_finger()
            || self.focus.contains_focused(window, cx);
        // What is between the buttons belongs to them.
        div()
            .absolute()
            .top_0()
            .right_0()
            .w(px(200.))
            .h_12()
            .block_mouse_except_scroll()
            .child(
                div()
                    .named(TOOLBAR)
                    .absolute()
                    .top_2()
                    .right_2()
                    .flex()
                    .gap_1()
                    .when(!is_shown, |row| row.opacity(0.))
                    .child(button(
                        (LARGER, "Zoom in"),
                        Icon::ZoomIn,
                        scale >= MOST_SCALE,
                        |stage, look| stage.scaled_from_middle(look, STEP_UP),
                    ))
                    .child(button(
                        (SMALLER, "Zoom out"),
                        Icon::ZoomOut,
                        scale <= LEAST_SCALE,
                        |stage, look| stage.scaled_from_middle(look, STEP_DOWN),
                    ))
                    .child(button(
                        (RESET, "Reset view"),
                        Icon::Scan,
                        scale == 1.,
                        |_, _| Look::FIRST,
                    )),
            )
    }
}

/// A button that does nothing now. A browser fades it as a whole, and GPUI each part of it, so the
/// icon gets the color that is left of it.
fn pale(
    (name, label): (Name, &'static str),
    icon: Icon,
    sizing: Sizing,
    theme: &Theme,
) -> Stateful<Div> {
    let colors = &theme.colors;
    let color = Hsla::from(colors.surface0).blend(Hsla::from(colors.foreground_muted).opacity(0.5));
    div()
        .named(name)
        .role(gpui::Role::Button)
        .aria_label(label)
        .flex_none()
        .size(Place::Picture.size(sizing))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .bg(Hsla::from(colors.surface2).opacity(0.5))
        .child(
            icon.draw(Place::Picture.glyph(sizing), sizing)
                .text_color(color),
        )
}

/// What the mouse and fingers do with the picture.
fn hear(own: &Entity<Zoom>, hitbox: &Hitbox, window: &mut Window) {
    let origin = hitbox.bounds.origin;
    let (view, area) = (own.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble
            && event.button == MouseButton::Left
            && area.is_hovered(window)
        {
            view.update(cx, |own, cx| own.press(event.position, cx));
        }
    });
    let view = own.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && event.dragging() {
            view.update(cx, |own, cx| own.pull(event.position, cx));
        }
    });
    let view = own.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            view.update(cx, |own, cx| own.let_go(event.click_count == 2, cx));
        }
    });
    let zoom_by = {
        let view = own.clone();
        move |by: f32, at: Point<Pixels>, cx: &mut App| {
            view.update(cx, |own, cx| {
                own.change(|stage, look| stage.scaled(look, by, at - origin), cx);
            });
        }
    };
    let (area, zoom) = (hitbox.clone(), zoom_by.clone());
    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && area.should_handle_scroll(window) {
            cx.stop_propagation();
            let down = -event.delta.pixel_delta(LINE).y;
            zoom(turned(down), event.position, cx);
        }
    });
    let area = hitbox.clone();
    window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && area.is_hovered(window) {
            cx.stop_propagation();
            // A browser makes a wheel of it.
            zoom_by(turned(px(event.delta * -100.)), event.position, cx);
        }
    });
    let (view, area) = (own.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        match event.phase {
            TouchPhase::Started if area.is_hovered(window) => {
                // It is not for anything below.
                window.prevent_default();
                view.update(cx, |own, cx| own.press(event.position, cx));
            }
            TouchPhase::Started => {}
            TouchPhase::Moved => view.update(cx, |own, cx| own.pull(event.position, cx)),
            TouchPhase::Ended => view.update(cx, |own, cx| own.lift(cx)),
            TouchPhase::Cancelled => view.update(cx, |own, cx| own.let_go(false, cx)),
        }
    });
}

impl Render for Zoom {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .named(self.name.clone())
            .role(gpui::Role::Image)
            .when_some(self.label.clone(), |picture, label| {
                picture.aria_label(label)
            })
            .track_focus(&self.focus)
            .on_hover(cx.listener(|own, is_hovered, _, cx| {
                own.is_hovered = *is_hovered;
                cx.notify();
            }))
            .relative()
            .size_full()
            .overflow_hidden()
            .child(Self::canvas(cx))
            .child(self.toolbar(window, cx))
    }
}
