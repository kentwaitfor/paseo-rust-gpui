//! The page itself: its picture, and the pointer over it.

#[cfg(target_os = "macos")]
use gpui::div;
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, ElementInputHandler, Entity, Hitbox,
    HitboxBehavior, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, ScrollEvent, Window, canvas, px, size,
};
use paseo_browser_link::{Button, Cursor, Held, PageAsk, Point as PagePoint, View};

use crate::pane::BrowserPane;
use crate::picture::Shown;

/// How far Chromium moves for each line of the wheel. On Linux, GPUI has three lines for a step of 53.
#[cfg(not(target_os = "macos"))]
const LINE: Pixels = px(53. / 3.);

#[cfg(target_os = "macos")]
const LINE: Pixels = px(40.);

/// On a Mac, the view with the picture takes the mouse unless something in front of it does.
const HITS: HitboxBehavior = if cfg!(target_os = "macos") {
    HitboxBehavior::BlockMouse
} else {
    HitboxBehavior::Normal
};

/// What the pointer does with the page.
#[derive(Default)]
pub struct Pointer {
    is_over: bool,
    /// It went down over the page, which then follows it everywhere.
    pressed: Option<Button>,
}

impl BrowserPane {
    pub(crate) fn page(&self, cx: &Context<Self>) -> impl IntoElement {
        let (measured, drawn) = (cx.entity(), cx.entity());
        let focus = self.focus.clone();
        let page = canvas(
            move |bounds, window, cx| {
                measure(&measured, bounds, window, cx);
                window.insert_hitbox(bounds, HITS)
            },
            move |bounds, hitbox, window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, drawn.clone()), cx);
                draw(&drawn, bounds, window, cx);
                let cursor = drawn.read_with(cx, |pane, cx| {
                    let tabs = pane.tabs.read(cx);
                    tabs.surface(&pane.id)
                        .map_or_else(Cursor::default, |surface| surface.cursor)
                });
                window.set_cursor_style(style(cursor), &hitbox);
                hear_pointer(&drawn, &hitbox, window);
            },
        )
        .size_full();
        #[cfg(target_os = "macos")]
        let page = {
            let under = self.layer.as_ref().map(|layer| layer.view());
            let under = under.map(|view| div().absolute().size_full().child(view));
            div().relative().size_full().children(under).child(page)
        };
        page
    }

    fn press(
        &mut self,
        event: &MouseDownEvent,
        at: PagePoint,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        let Some(button) = button_of(event.button) else {
            return;
        };
        self.pointer.pressed = Some(button);
        let clicks = event.click_count.clamp(1, 3) as u8;
        let held = held(event.modifiers, Some(button));
        self.ask(
            PageAsk::Button {
                at,
                button,
                pressed: true,
                clicks,
                held,
            },
            cx,
        );
    }

    fn release(&mut self, event: &MouseUpEvent, at: PagePoint, cx: &mut Context<Self>) {
        let Some(button) =
            button_of(event.button).filter(|button| self.pointer.pressed == Some(*button))
        else {
            return;
        };
        self.pointer.pressed = None;
        let clicks = event.click_count.clamp(1, 3) as u8;
        let held = held(event.modifiers, None);
        self.ask(
            PageAsk::Button {
                at,
                button,
                pressed: false,
                clicks,
                held,
            },
            cx,
        );
    }

    fn point(
        &mut self,
        event: &MouseMoveEvent,
        at: PagePoint,
        is_over: bool,
        cx: &mut Context<Self>,
    ) {
        let was_over = std::mem::replace(&mut self.pointer.is_over, is_over);
        if is_over || self.pointer.pressed.is_some() {
            let held = held(event.modifiers, self.pointer.pressed);
            self.ask(PageAsk::PointerMoved { at, held }, cx);
        } else if was_over {
            self.ask(PageAsk::PointerLeft, cx);
        }
    }
}

/// Tells the page how large it is, once the window is drawn.
fn measure(pane: &Entity<BrowserPane>, bounds: Bounds<Pixels>, window: &Window, cx: &mut App) {
    let units = |length: Pixels| (length.as_f32().round() as u32).max(1);
    let view = View {
        width: units(bounds.size.width),
        height: units(bounds.size.height),
        scale: window.scale_factor(),
    };
    pane.read(cx).origin.set(bounds.origin);
    if !pane.read(cx).has_room(view) {
        let pane = pane.clone();
        window.defer(cx, move |window, cx| {
            pane.update(cx, |pane, cx| pane.gets_room(view, window, cx))
        });
    }
}

fn draw(pane: &Entity<BrowserPane>, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (tabs, id) = pane.read_with(cx, |pane, _| (pane.tabs.clone(), pane.id.clone()));
    let shown = tabs.update(cx, |tabs, cx| tabs.picture(&id, window, cx));
    #[cfg(target_os = "macos")]
    if let Some(layer) = &pane.read(cx).layer {
        let surface = match &shown {
            Some(Shown::Surface(surface)) => Some(&**surface),
            _ => None,
        };
        layer.show(surface, window.scale_factor());
    }
    let Some(picture) = shown.and_then(Shown::image) else {
        return;
    };
    // While the size changes, the last picture keeps its own.
    let (pixels, scale) = (picture.size(0), window.scale_factor());
    let own = size(
        px(pixels.width.0 as f32 / scale),
        px(pixels.height.0 as f32 / scale),
    );
    let place = Bounds::new(bounds.origin, own);
    if let Err(error) = window.paint_image(place, place, Default::default(), picture, 0, false) {
        eprintln!("The page was not drawn: {error}");
    }
}

fn hear_pointer(pane: &Entity<BrowserPane>, hitbox: &Hitbox, window: &mut Window) {
    let origin = hitbox.bounds.origin;
    let of_page = move |at: Point<Pixels>| {
        let at = at - origin;
        PagePoint {
            x: at.x.as_f32(),
            y: at.y.as_f32(),
        }
    };
    let (own, over) = (pane.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && over.is_hovered(window) {
            own.update(cx, |pane, cx| {
                pane.press(event, of_page(event.position), window, cx)
            });
        }
    });
    let own = pane.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            own.update(cx, |pane, cx| {
                pane.release(event, of_page(event.position), cx)
            });
        }
    });
    let (own, over) = (pane.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble {
            let is_over = over.is_hovered(window);
            own.update(cx, |pane, cx| {
                pane.point(event, of_page(event.position), is_over, cx)
            });
        }
    });
    let (own, over) = (pane.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && over.should_handle_scroll(window) {
            let by = event.delta.pixel_delta(LINE);
            let by = PagePoint {
                x: by.x.as_f32(),
                y: by.y.as_f32(),
            };
            let ask = PageAsk::Wheel {
                at: of_page(event.position),
                by,
                held: held(event.modifiers, None),
            };
            own.update(cx, |pane, cx| pane.ask(ask, cx));
        }
    });
}

fn button_of(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        MouseButton::Right => Some(Button::Right),
        MouseButton::Navigate(_) => None,
    }
}

pub fn held(modifiers: Modifiers, button: Option<Button>) -> Held {
    Held {
        shift: modifiers.shift,
        control: modifiers.control,
        alt: modifiers.alt,
        platform: modifiers.platform,
        button,
    }
}

fn style(cursor: Cursor) -> CursorStyle {
    match cursor {
        Cursor::Arrow => CursorStyle::Arrow,
        Cursor::Hand => CursorStyle::PointingHand,
        Cursor::Text => CursorStyle::IBeam,
        Cursor::Cross => CursorStyle::Crosshair,
        Cursor::Grab => CursorStyle::OpenHand,
        Cursor::Grabbing => CursorStyle::ClosedHand,
        Cursor::NotAllowed => CursorStyle::OperationNotAllowed,
        Cursor::ResizeColumn => CursorStyle::ResizeColumn,
        Cursor::ResizeRow => CursorStyle::ResizeRow,
        // GPUI has none that cannot be seen.
        Cursor::Hidden => CursorStyle::Arrow,
    }
}
