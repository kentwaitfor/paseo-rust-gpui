//! A picture or a diagram that covers the window, and that can be made still larger.

mod diagram;
mod place;

use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClickEvent, Context, Corners, CursorStyle,
    DevicePixels, DispatchPhase, Div, Entity, Hitbox, HitboxBehavior, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Point, ScrollEvent, Size,
    TouchDragEvent, TouchPhase, Window, anchored, canvas, deferred, div, point, px,
};
use web_time::Instant;

use self::diagram::DiagramView;
use self::place::{LEAST_SCALE, Look, MOST_SCALE, Stage, turned};
use crate::button::{Place, icon_button};
use crate::content::{Bitmap, Picture};
use crate::control::{Control, Ring};
use crate::curve::ease_in;
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{
    LIGHTBOX, LIGHTBOX_BESIDE, LIGHTBOX_BROKEN, LIGHTBOX_CLOSE, LIGHTBOX_LARGER, LIGHTBOX_PICTURE,
    LIGHTBOX_RESET, LIGHTBOX_SMALLER, LIGHTBOX_TOOLBAR, Name, Named,
};
use crate::pointer::Pointer;
use crate::popup::{Opening, is_compact};
use crate::system_view::covers;
use crate::theme::{ActiveTheme, Theme, radius};

/// Over everything, also over the menu or the sheet that it was opened from.
const LAYER: usize = 2;
const FADE: Duration = Duration::from_millis(300);
/// The mouse has moved a picture, and not pressed it, after this.
const STILL: f32 = 3.;
/// Two taps of a finger belong together.
const TWICE: Duration = Duration::from_millis(500);
/// How much of the window is left out.
const DARK: f32 = 0.9;
const LARGER: f32 = 1.25;
const SMALLER: f32 = 0.8;
/// How far apart the notches of a wheel are.
const LINE: Pixels = px(40.);
/// A drawing is not made sharper than this, because that would take long and much memory.
const SHARPEST: f32 = 4096.;

/// Draws nothing until somebody opens it. It is only dark while the picture is still to come.
pub struct Lightbox {
    opening: Opening,
    shown: Option<Shown>,
    diagram: Option<DiagramView>,
    /// There is a picture, but it can't be shown.
    is_broken: bool,
}

struct Shown {
    bitmap: Arc<Bitmap>,
    since: Instant,
    look: Look,
    /// As it was drawn last.
    area: Option<Size<Pixels>>,
    drag: Option<Drag>,
    tapped: Option<Instant>,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    from: Point<Pixels>,
    look: Look,
    has_moved: bool,
}

impl Lightbox {
    pub fn new(cx: &App) -> Self {
        Self {
            opening: Opening::new(cx),
            shown: None,
            diagram: None,
            is_broken: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.opening.is_open()
    }

    pub fn open(&mut self, picture: Picture, window: &mut Window, cx: &mut Context<Self>) {
        self.opening.open(window, cx);
        self.show(picture, window, cx);
    }

    /// Shows this in place of what was there, if it is still open.
    pub fn show(&mut self, picture: Picture, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        cx.notify();
        self.shown = None;
        self.diagram = None;
        self.is_broken = matches!(picture, Picture::Unavailable);
        let Picture::Ready(bitmap) = picture else {
            return;
        };
        if let Some(diagram) = bitmap.diagram().cloned() {
            self.diagram = Some(DiagramView::new(bitmap, diagram, window, cx));
            return;
        }
        self.shown = Some(Shown {
            bitmap,
            since: cx.background_executor().now(),
            look: Look::FIRST,
            area: None,
            drag: None,
            tapped: None,
        });
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.close(window, cx) {
            self.shown = None;
            self.diagram = None;
            cx.notify();
        }
    }

    fn hear_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.close(window, cx);
        }
    }

    fn change(&mut self, change: impl FnOnce(&Stage, Look) -> Look, cx: &mut Context<Self>) {
        if let Some(shown) = &mut self.shown
            && let Some(stage) = shown.stage()
        {
            shown.look = change(&stage, shown.look);
            cx.notify();
        }
    }

    fn press(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(shown) = &mut self.shown {
            shown.drag = Some(Drag {
                from: at,
                look: shown.look,
                has_moved: false,
            });
            cx.notify();
        }
    }

    fn pull(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.shown else { return };
        let stage = shown.stage();
        let Some((drag, stage)) = shown.drag.as_mut().zip(stage) else {
            return;
        };
        let by = to - drag.from;
        drag.has_moved |= by.magnitude() > f64::from(STILL);
        shown.look = stage.moved(drag.look, by);
        cx.notify();
    }

    /// `at` is where it is in the area. `None` if the system took the finger away.
    fn let_go(
        &mut self,
        at: Option<Point<Pixels>>,
        is_second: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = &mut self.shown else { return };
        let Some(drag) = shown.drag.take() else {
            return;
        };
        cx.notify();
        let Some((at, stage)) = at.zip(shown.stage()) else {
            return;
        };
        if drag.has_moved {
            return;
        }
        if !stage.picture(shown.look).contains(&at) {
            self.close(window, cx);
        } else if is_second {
            shown.look = Look::FIRST;
        }
    }

    /// A finger has no second click of its own.
    fn is_second_tap(&mut self, now: Instant) -> bool {
        let Some(shown) = &mut self.shown else {
            return false;
        };
        let before = shown.tapped.replace(now);
        before.is_some_and(|before| now.saturating_duration_since(before) < TWICE)
    }
}

impl Shown {
    fn stage(&self) -> Option<Stage> {
        Some(Stage::new(self.area?, self.bitmap.aspect()))
    }

    /// Goes back to the start if the window has another size now.
    fn lay_out(&mut self, area: Size<Pixels>) -> Stage {
        if self.area.is_some_and(|before| before != area) {
            self.look = Look::FIRST;
            self.drag = None;
        }
        self.area = Some(area);
        Stage::new(area, self.bitmap.aspect())
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
        let elapsed = cx.background_executor().now() - self.since;
        let frame = self.bitmap.frame(elapsed);
        if let Some((_, rest)) = frame {
            // It stands still in between.
            let view = window.current_view();
            let timer = cx.background_executor().timer(rest);
            window
                .spawn(cx, async move |cx| {
                    timer.await;
                    // The window may be closing.
                    let _ = cx.update(|_, cx| cx.notify(view));
                })
                .detach();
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
}

/// A button that does nothing now. A browser fades it as a whole, and GPUI each part of it, so the
/// icon gets the color that is left of it over the dark window.
fn pale((name, label): (Name, &'static str), icon: Icon, sizing: Sizing, theme: &Theme) -> Control {
    let colors = &theme.colors;
    let behind = gpui::black().blend(gpui::Hsla::from(colors.surface0).opacity(1. - DARK));
    let color = behind.blend(gpui::Hsla::from(colors.foreground_muted).opacity(0.5));
    let button = div()
        .named(name.clone())
        .role(gpui::Role::Button)
        .aria_label(label)
        .flex_none()
        .size(Place::Picture.size(sizing))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .bg(gpui::Hsla::from(colors.surface2).opacity(0.5))
        .child(
            icon.draw(Place::Picture.glyph(sizing), sizing)
                .text_color(color),
        );
    Control::new(name, button, Ring::Inside(radius::MD)).inert(true)
}

/// What the mouse and fingers do with the picture.
fn hear(own: &Entity<Lightbox>, hitbox: &Hitbox, window: &mut Window) {
    let origin = hitbox.bounds.origin;
    let (view, area) = (own.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble
            && event.button == MouseButton::Left
            && area.is_hovered(window)
        {
            window.prevent_default();
            cx.stop_propagation();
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
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            let at = event.position - origin;
            view.update(cx, |own, cx| {
                own.let_go(Some(at), event.click_count == 2, window, cx);
            });
        }
    });
    let (view, area) = (own.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && area.should_handle_scroll(window) {
            cx.stop_propagation();
            let by = turned(-event.delta.pixel_delta(LINE).y);
            let at = event.position - origin;
            view.update(cx, |own, cx| {
                own.change(|stage, look| stage.scaled(look, by, at), cx);
            });
        }
    });
    let (view, area) = (own.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && area.is_hovered(window) {
            cx.stop_propagation();
            // A browser makes a wheel of it.
            let by = turned(px(event.delta * -100.));
            let at = event.position - origin;
            view.update(cx, |own, cx| {
                own.change(|stage, look| stage.scaled(look, by, at), cx);
            });
        }
    });
    let (view, area) = (own.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        let at = event.position - origin;
        match event.phase {
            TouchPhase::Started if area.is_hovered(window) => {
                // It is not for anything below.
                window.prevent_default();
                view.update(cx, |own, cx| own.press(event.position, cx));
            }
            TouchPhase::Started => {}
            TouchPhase::Moved => view.update(cx, |own, cx| own.pull(event.position, cx)),
            TouchPhase::Ended => {
                let now = cx.background_executor().now();
                view.update(cx, |own, cx| {
                    let is_second = own.is_second_tap(now);
                    own.let_go(Some(at), is_second, window, cx);
                });
            }
            TouchPhase::Cancelled => view.update(cx, |own, cx| own.let_go(None, false, window, cx)),
        }
    });
}

impl Lightbox {
    fn canvas(cx: &Context<Self>) -> impl IntoElement + use<> {
        let own = cx.entity();
        let prepaint = move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
            window.insert_hitbox(bounds, HitboxBehavior::BlockMouse)
        };
        let paint =
            move |bounds: Bounds<Pixels>, hitbox: Hitbox, window: &mut Window, cx: &mut App| {
                hear(&own, &hitbox, window);
                own.update(cx, |own, cx| {
                    let Some(shown) = &mut own.shown else { return };
                    let stage = shown.lay_out(bounds.size);
                    let cursor = match (stage.can_move(shown.look.scale), shown.drag) {
                        (false, _) => CursorStyle::Arrow,
                        (true, None) => CursorStyle::OpenHand,
                        (true, Some(_)) => CursorStyle::ClosedHand,
                    };
                    window.set_cursor_style(cursor, &hitbox);
                    let mut picture = stage.picture(shown.look);
                    picture.origin += bounds.origin;
                    shown.paint(picture, window, cx);
                });
            };
        canvas(prepaint, paint).absolute().size_full()
    }

    fn toolbar(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        type Do = fn(&mut Lightbox, &mut Window, &mut Context<Lightbox>);
        let scale = self.shown.as_ref().map_or(1., |shown| shown.look.scale);
        let sizing = if is_compact(window) {
            Sizing::Touch
        } else {
            Sizing::Pointer
        };
        let theme = cx.theme();
        let button = |named: (Name, &'static str), icon, is_disabled, act: Do| -> Control {
            if is_disabled {
                return pale(named, icon, sizing, theme);
            }
            let color = theme.colors.foreground_muted;
            let press = cx.listener(move |own, _: &ClickEvent, window, cx| act(own, window, cx));
            icon_button(named, icon, color, Place::Picture, sizing, theme).on_click(Box::new(press))
        };
        // They stay for a finger and for the keyboard.
        let is_shown = Pointer::of(cx).is_finger()
            || window.is_window_hovered()
            || (self.opening.focus().contains_focused(window, cx)
                && !self.opening.focus().is_focused(window));
        // What is between the buttons belongs to them.
        div()
            .absolute()
            .top_0()
            .right_0()
            .w(px(200.))
            .h_12()
            .occlude()
            .child(
                div()
                    .named(LIGHTBOX_TOOLBAR)
                    .absolute()
                    .top_2()
                    .right_2()
                    .flex()
                    .gap_1()
                    .when(!is_shown, |row| row.opacity(0.))
                    .child(button(
                        (LIGHTBOX_LARGER, "Zoom in"),
                        Icon::ZoomIn,
                        scale >= MOST_SCALE,
                        |own, _, cx| own.change(|to, look| to.scaled_from_middle(look, LARGER), cx),
                    ))
                    .child(button(
                        (LIGHTBOX_SMALLER, "Zoom out"),
                        Icon::ZoomOut,
                        scale <= LEAST_SCALE,
                        |own, _, cx| {
                            own.change(|to, look| to.scaled_from_middle(look, SMALLER), cx);
                        },
                    ))
                    .child(button(
                        (LIGHTBOX_RESET, "Reset view"),
                        Icon::Scan,
                        scale == 1.,
                        |own, _, cx| own.change(|_, _| Look::FIRST, cx),
                    ))
                    .child(button(
                        (LIGHTBOX_CLOSE, "Close image"),
                        Icon::X,
                        false,
                        Self::close,
                    )),
            )
    }
}

impl Render for Lightbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(diagram) = &self.diagram {
            let diagram = diagram.render(window, cx);
            return self.over_everything(diagram, window, cx);
        }
        if !self.is_open() {
            return gpui::Empty.into_any_element();
        }
        if self.shown.is_none() {
            let page = self.without_picture(window, cx);
            return self.over_everything(page, window, cx);
        }
        let insets = window.insets().safe_area;
        let picture = div()
            .named(LIGHTBOX_PICTURE)
            .role(gpui::Role::Image)
            .aria_label("Open image attachment")
            .absolute()
            .top(insets.top)
            .right(insets.right)
            .bottom(insets.bottom)
            .left(insets.left)
            .overflow_hidden()
            .child(Self::canvas(cx))
            .child(self.toolbar(window, cx));
        let page = div()
            .size_full()
            .bg(gpui::black().opacity(DARK))
            .child(picture);
        self.over_everything(page, window, cx)
    }
}

impl Lightbox {
    /// A press beside the text closes it.
    fn without_picture(&self, window: &Window, cx: &Context<Self>) -> Div {
        let insets = window.insets().safe_area;
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let text = self.is_broken.then(|| {
            div()
                .named(LIGHTBOX_BROKEN)
                .role(gpui::Role::Label)
                .aria_label("Couldn't load image")
                .occlude()
                .text_size(size)
                .line_height(line_height(size, window))
                .text_color(theme.colors.foreground_muted)
                .child("Couldn't load image")
        });
        let beside = div()
            .named(LIGHTBOX_BESIDE)
            .role(gpui::Role::Button)
            .aria_label("Dismiss image")
            .absolute()
            .size_full()
            .on_click(cx.listener(|own, _: &ClickEvent, window, cx| own.close(window, cx)));
        div()
            .size_full()
            .bg(gpui::black().opacity(DARK))
            .pt(insets.top)
            .pr(insets.right)
            .pb(insets.bottom)
            .pl(insets.left)
            .flex()
            .items_center()
            .justify_center()
            .child(beside)
            .children(text)
    }

    fn over_everything(&self, page: Div, window: &Window, cx: &Context<Self>) -> AnyElement {
        let area = window.viewport_size();
        let whole = div()
            .named(LIGHTBOX)
            .track_focus(self.opening.focus())
            .on_key_down(cx.listener(Self::hear_key))
            .relative()
            .w(area.width)
            .h(area.height)
            .occlude()
            .child(covers(px(0.)))
            .child(page)
            .with_animation(
                "lightbox-fade",
                Animation::new(FADE).with_easing(ease_in),
                |whole, part| whole.opacity(part),
            );
        let whole = anchored().position(point(px(0.), px(0.))).child(whole);
        deferred(whole).with_priority(LAYER).into_any_element()
    }
}
