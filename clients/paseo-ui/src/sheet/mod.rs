//! What comes up from the end of a narrow window in place of a picker or a menu. A person drags it
//! higher or away.

mod motion;

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, DispatchPhase, Element, ElementId, Entity,
    EventEmitter, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollEvent,
    ScrollHandle, ScrollSource, Style, TouchPhase, Window, black, div, point, px, relative, size,
};

use self::motion::{Hold, Motion, stop_after};
use crate::button::{Place, icon_button};
use crate::color::Color;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::popup::backdrop;
use crate::scroller;
use crate::swipe::{Speed, end_momentum};
use crate::theme::{ActiveTheme, Theme, radius};

pub const HANDLE: Name = Name::new("sheet-handle");
const CLOSE: Name = Name::new("sheet-close");
const BACKDROP: Name = Name::new("sheet-backdrop");

/// Its grip, and what is around that.
const HANDLE_HEIGHT: Pixels = px(24.);
/// Of the window's width.
const GRIP_WIDTH: f32 = 0.075;
/// In every theme.
const GRIP: Color = Color::hex(0x52_52_5b);
const DIMMED: f32 = 0.45;

/// How high it can be, as parts of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Stops {
    /// It opens at the first one, which is the lower one.
    Two(f32, f32),
    /// As high as what it holds, up to this.
    Content(f32),
}

/// Nothing of the sheet is in the window any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Gone;

/// Closes what the sheet belongs to, after somebody pressed beside it or dragged it away.
pub(crate) type Leave = Rc<dyn Fn(&mut Window, &mut App)>;

/// Where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    Away,
    Lowest,
    Highest,
}

/// Where a sheet is. Its owner says what is in it.
pub(crate) struct Sheet {
    stops: Stops,
    goal: Goal,
    motion: Motion,
    /// When `motion` was last looked at.
    looked_at: Duration,
    /// The time since it was made.
    clock: Box<dyn Fn(&App) -> Duration>,
    shown: bool,
    /// The heights of the last picture.
    heights: Heights,
    drag: Option<Drag>,
    had_keyboard: bool,
    scroll: ScrollHandle,
}

struct Drag {
    hold: Hold,
    speed: Speed,
    /// Where the mouse was, if it is one.
    mouse: Option<Pixels>,
    on_handle: bool,
    from_highest: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Heights {
    window: f32,
    lowest: f32,
    highest: f32,
}

impl Heights {
    fn of(self, goal: Goal) -> f32 {
        match goal {
            Goal::Away => 0.,
            Goal::Lowest => self.lowest,
            Goal::Highest => self.highest,
        }
    }
}

impl EventEmitter<Gone> for Sheet {}

impl Sheet {
    pub(crate) fn new(stops: Stops, cx: &Context<Self>) -> Self {
        let made = cx.background_executor().now();
        Self {
            stops,
            goal: Goal::Away,
            motion: Motion::at(0.),
            looked_at: Duration::ZERO,
            clock: Box::new(move |cx| cx.background_executor().now() - made),
            shown: false,
            heights: Heights::default(),
            drag: None,
            had_keyboard: false,
            scroll: ScrollHandle::new(),
        }
    }

    /// `scroll` is of the part of the content that scrolls. It does so only while the sheet is as
    /// high as it can be.
    pub(crate) fn open(&mut self, scroll: ScrollHandle, cx: &mut Context<Self>) {
        self.scroll = scroll;
        self.goal = Goal::Lowest;
        self.shown = true;
        self.drag = None;
        self.had_keyboard = false;
        self.looked_at = self.now(cx);
        cx.notify();
    }

    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        self.goal = Goal::Away;
        self.drag = None;
        cx.notify();
    }

    /// Takes it away at once, for a window that is not narrow.
    pub(crate) fn hide(&mut self, cx: &mut Context<Self>) {
        self.close(cx);
        self.shown = false;
        self.motion = Motion::at(0.);
        self.heights = Heights::default();
    }

    pub(crate) const fn scroll(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// Also while it leaves.
    pub(crate) const fn is_shown(&self) -> bool {
        self.shown
    }

    fn now(&self, cx: &App) -> Duration {
        (self.clock)(cx)
    }

    /// Where it is in the next picture. It has to be told once for each.
    fn advance(&mut self, heights: Heights, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let now = self.now(cx);
        let passed = now.saturating_sub(self.looked_at);
        self.looked_at = now;
        let resized = self.heights.window != heights.window;
        let was_open = self.heights != Heights::default();
        self.heights = heights;
        // On a phone it makes room for the keyboard.
        let has_keyboard = window.insets().ime.bottom > px(0.);
        if has_keyboard && !self.had_keyboard && self.goal == Goal::Lowest {
            self.goal = Goal::Highest;
        }
        self.had_keyboard = has_keyboard;
        if self.is_dragged() {
            return self.motion.place();
        }
        let to = heights.of(self.goal);
        self.motion = self.motion.after(passed);
        if self.motion.goal() != to {
            self.motion = if resized && was_open && self.goal != Goal::Away {
                Motion::at(to)
            } else {
                self.motion.towards(to)
            };
        }
        if self.motion.is_moving() {
            window.request_animation_frame();
        } else if self.goal == Goal::Away && self.shown {
            self.shown = false;
            self.heights = Heights::default();
            // While the window is drawn, nobody would notice.
            cx.defer_in(window, |_, _, cx| {
                cx.emit(Gone);
                cx.notify();
            });
        }
        self.motion.place()
    }

    fn is_dragged(&self) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|drag| drag.hold.is_followed())
    }

    fn is_highest(&self) -> bool {
        self.motion.place() >= self.heights.highest - 0.5
    }

    fn scrolled(&self) -> f32 {
        f32::from(-self.scroll.offset().y).max(0.)
    }

    fn hold(&mut self, mouse: Option<Pixels>, on_handle: bool) {
        self.drag = (self.goal != Goal::Away).then(|| Drag {
            hold: Hold::new(),
            speed: Speed::new(),
            mouse,
            on_handle,
            from_highest: self.is_highest(),
        });
    }

    /// Something that holds it moved. False if that is for what scrolls in it.
    fn drag(&mut self, up: f32, cx: &mut Context<Self>) -> bool {
        let (now, place, scrolled) = (self.now(cx), self.motion.place(), self.scrolled());
        let highest = self.heights.highest;
        let can_scroll = self.scroll.max_offset().y > px(0.);
        let Some(drag) = &mut self.drag else {
            return false;
        };
        drag.speed.add(up, now);
        let by_content = can_scroll && !drag.on_handle && drag.mouse.is_none();
        let scrolled = if by_content && drag.from_highest {
            scrolled
        } else {
            0.
        };
        let Some(to) = drag.hold.step(up, place, highest, scrolled, by_content) else {
            return !by_content || place < highest - 0.5;
        };
        let is_for_content = by_content && place >= highest && to >= highest;
        self.motion = Motion::at(to);
        cx.notify();
        !is_for_content
    }

    /// Nothing holds it any more. True if it was moved.
    fn release(&mut self, cancelled: bool, cx: &mut Context<Self>) -> bool {
        let now = self.now(cx);
        let Some(drag) = self.drag.take() else {
            return false;
        };
        if !drag.hold.is_followed() {
            return false;
        }
        let Heights {
            lowest, highest, ..
        } = self.heights;
        let speed = if cancelled { 0. } else { drag.speed.at(now) };
        let place = self.motion.place();
        self.looked_at = now;
        if place == highest && drag.from_highest && !drag.on_handle {
            // Only what it holds has scrolled.
            return false;
        }
        let to = stop_after(place, speed, &[lowest, highest]);
        self.goal = if to == 0. {
            Goal::Away
        } else if to == lowest {
            Goal::Lowest
        } else {
            Goal::Highest
        };
        self.motion = self.motion.thrown(to, speed / 2.);
        cx.notify();
        true
    }

    /// A finger, before anything in the sheet hears of it.
    fn hear_finger(
        &mut self,
        event: &ScrollEvent,
        (is_inside, on_handle): (bool, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.source != ScrollSource::Touch {
            // A wheel does nothing while a finger would move the sheet.
            return is_inside && !self.is_highest();
        }
        let up = -f32::from(event.delta.pixel_delta(px(1.)).y);
        match event.touch_phase {
            TouchPhase::Started => {
                scroller::keep_all(cx);
                if is_inside {
                    self.hold(None, on_handle);
                    return self.drag(up, cx);
                }
                false
            }
            TouchPhase::Moved => self.drag(up, cx),
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let was_dragged = self.release(event.touch_phase == TouchPhase::Cancelled, cx);
                if was_dragged {
                    window.defer(cx, end_momentum);
                }
                was_dragged
            }
        }
    }
}

/// Closes the sheet, at the end of its title.
pub(crate) fn close_button(leave: Leave, theme: &Theme) -> impl IntoElement {
    icon_button(
        (CLOSE, "Close"),
        Icon::X,
        theme.colors.foreground_muted,
        Place::Header,
        Sizing::Touch,
        theme,
    )
    .on_click(Box::new(move |_, window, cx| leave(window, cx)))
    .rounded(radius::FULL)
}

/// Draws `sheet` over the whole window, with what `make` makes in it. In a sheet with two stops that
/// is as high as the sheet.
pub(crate) fn sheet(
    sheet: Entity<Sheet>,
    name: Name,
    leave: Leave,
    make: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> impl IntoElement {
    Drawing {
        sheet,
        name,
        leave,
        make: Box::new(make),
    }
}

type Make = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Drawing {
    sheet: Entity<Sheet>,
    name: Name,
    leave: Leave,
    make: Make,
}

impl Element for Drawing {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: gpui::Position::Absolute,
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let area = window.viewport_size();
        let height = f32::from(area.height);
        let keyboard = window.insets().ime.bottom;
        let stops = self.sheet.read(cx).stops;
        let content = (self.make)(window, cx);
        let mut body = div().w_full().flex().flex_col().child(content);
        let (lowest, highest) = match stops {
            Stops::Two(lowest, highest) => (lowest * height, highest * height),
            Stops::Content(most) => {
                let room = (px(most * height) - HANDLE_HEIGHT).max(px(0.));
                body = body.max_h(room);
                // What has been measured cannot be drawn, so it is made twice.
                let measured = div().w_full().flex().flex_col().max_h(room);
                let mut measured = measured.child((self.make)(window, cx)).into_any_element();
                let width = AvailableSpace::Definite(area.width);
                let any = AvailableSpace::MaxContent;
                let content = measured.layout_as_root(size(width, any), window, cx);
                let high = f32::from(content.height.min(room) + HANDLE_HEIGHT);
                (high, high)
            }
        };
        let heights = Heights {
            window: height,
            lowest,
            highest,
        };
        let (place, is_leaving) = self.sheet.update(cx, |sheet, cx| {
            let place = sheet.advance(heights, window, cx);
            (place, sheet.goal == Goal::Away)
        });
        // It leaves as a whole, and what it holds is not squeezed before that.
        let own_height = px(place.max(lowest));
        let body = body.h((own_height - HANDLE_HEIGHT - keyboard).max(px(0.)));
        let theme = cx.theme();
        let grip = div()
            .h(px(4.))
            .w(area.width * GRIP_WIDTH)
            .rounded(radius::BASE)
            .bg(GRIP);
        let handle = div()
            .named(HANDLE)
            .flex_none()
            .h(HANDLE_HEIGHT)
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(grip);
        let frame = div()
            .named(self.name.clone())
            .role(Role::Dialog)
            .occlude()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_t(radius::XL2)
            .bg(theme.colors.surface0)
            .child(handle)
            .child(body);
        let leave = self.leave.clone();
        let behind = backdrop(BACKDROP, move |window, cx| leave(window, cx));
        let dimmed = DIMMED * (place / lowest.max(1.)).clamp(0., 1.);
        let mut behind = div()
            .size_full()
            .bg(black().opacity(dimmed))
            .child(behind)
            .into_any_element();
        behind.layout_as_root(area.map(AvailableSpace::Definite), window, cx);
        window.defer_draw(behind, Point::default(), 1, None);
        let top = point(px(0.), area.height - px(place));
        let mut held = Held {
            sheet: (!is_leaving).then(|| self.sheet.clone()),
            leave: self.leave.clone(),
            content: frame.into_any_element(),
        }
        .into_any_element();
        let own_size = size(area.width, own_height).map(AvailableSpace::Definite);
        held.layout_as_root(own_size, window, cx);
        window.defer_draw(held, top, 1, None);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// Hears what holds the sheet before the content does.
struct Held {
    /// None while it leaves.
    sheet: Option<Entity<Sheet>>,
    leave: Leave,
    content: AnyElement,
}

impl Element for Held {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let content = self.content.request_layout(window, cx);
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [content], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.content.prepaint(window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(sheet) = &self.sheet {
            let place = move |at: Point<Pixels>, hitbox: &Hitbox, window: &Window| {
                let is_inside = hitbox.is_hovered_at(at, window);
                (is_inside, at.y < bounds.top() + HANDLE_HEIGHT)
            };
            let (own, area) = (sheet.clone(), hitbox.clone());
            let leave = self.leave.clone();
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                let at = place(event.position, &area, window);
                if phase == DispatchPhase::Capture
                    && own.update(cx, |sheet, cx| sheet.hear_finger(event, at, window, cx))
                {
                    cx.stop_propagation();
                    if own.read(cx).goal == Goal::Away {
                        leave(window, cx);
                    }
                }
            });
            let (own, area) = (sheet.clone(), hitbox.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                let (is_inside, on_handle) = place(event.position, &area, window);
                if phase == DispatchPhase::Capture && is_inside && event.button == MouseButton::Left
                {
                    own.update(cx, |sheet, _| {
                        sheet.hold(Some(event.position.y), on_handle);
                    });
                }
            });
            let own = sheet.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                own.update(cx, |sheet, cx| {
                    let Some(drag) = &mut sheet.drag else {
                        return;
                    };
                    let Some(last) = drag.mouse else {
                        return;
                    };
                    if event.pressed_button == Some(MouseButton::Left) {
                        drag.mouse = Some(event.position.y);
                        sheet.drag((last - event.position.y).into(), cx);
                    } else {
                        sheet.release(true, cx);
                    }
                });
            });
            let (own, leave) = (sheet.clone(), self.leave.clone());
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                // What was dragged was not pressed.
                if phase == DispatchPhase::Capture
                    && own.update(cx, |sheet, cx| {
                        sheet.drag.as_ref().is_some_and(|drag| drag.mouse.is_some())
                            && sheet.release(false, cx)
                    })
                {
                    cx.stop_propagation();
                    if own.read(cx).goal == Goal::Away {
                        leave(window, cx);
                    }
                }
            });
        }
        self.content.paint(window, cx);
    }
}
