//! What comes up from the end of a narrow window. A person drags it higher or away.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, DispatchPhase, Element, ElementId, Entity,
    EventEmitter, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollEvent,
    ScrollHandle, ScrollSource, Style, TouchPhase, Window, black, div, point, px, relative, size,
};

use super::header::HEADER_HEIGHT;
use super::motion::{Hold, Motion, stop_after};
use crate::color::Color;
use crate::names::{self, Name, Named};
use crate::popup::backdrop;
use crate::scroller;
use crate::shell::end_momentum;
use crate::speed::Movements;
use crate::system_view::{cover, shade};
use crate::theme::{ActiveTheme, radius};

const BACKDROP: Name = Name::new("sheet-backdrop");

/// Its grip, and what is around that.
const HANDLE_HEIGHT: Pixels = px(24.);
/// Of the window's width.
const GRIP_WIDTH: f32 = 0.075;
/// In every theme.
const GRIP: Color = Color::hex(0x52_52_5b);

/// How it looks, and how dark what is behind it gets.
#[derive(Debug, Clone, Copy)]
struct Look {
    is_raised: bool,
    dimmed: f32,
}

const PLAIN: Look = Look {
    is_raised: false,
    dimmed: 0.45,
};
const RAISED: Look = Look {
    is_raised: true,
    dimmed: 0.5,
};

/// How high it can be, as parts of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Stops {
    /// It opens at the first one, which is the lower one.
    Two(f32, f32),
    /// As high as what it holds, up to this.
    Content(f32),
    /// Always this high. What is below its header scrolls by itself and never moves the sheet.
    Tall(f32),
}

/// Nothing of the sheet is in the window any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Gone;

/// Closes what the sheet belongs to, after somebody pressed beside it or dragged it away. False if
/// it cannot be closed now.
pub(crate) type Leave = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

/// Where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    Away,
    Lowest,
    Highest,
}

/// Where a sheet is. Its owner says what is in it.
pub(crate) struct Panel {
    stops: Stops,
    goal: Goal,
    motion: Motion,
    /// When `motion` was last looked at.
    looked_at: Duration,
    /// The time since it was made.
    clock: Box<dyn Fn(&App) -> Duration>,
    shown: bool,
    /// It has come to a stop since it was opened.
    has_arrived: bool,
    /// The heights of the last picture.
    heights: Heights,
    drag: Option<Drag>,
    /// Where it was before the keyboard of the phone came.
    before_keyboard: Option<Goal>,
    comes_back: bool,
    scroll: ScrollHandle,
    /// Where something else scrolls, whatever the sheet does.
    apart: Option<Bounds<Pixels>>,
}

struct Drag {
    hold: Hold,
    speed: Movements,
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

impl EventEmitter<Gone> for Panel {}

impl Panel {
    pub(crate) fn new(stops: Stops, cx: &Context<Self>) -> Self {
        let made = cx.background_executor().now();
        Self {
            stops,
            goal: Goal::Away,
            motion: Motion::at(0.),
            looked_at: Duration::ZERO,
            clock: Box::new(move |cx| cx.background_executor().now() - made),
            shown: false,
            has_arrived: false,
            heights: Heights::default(),
            drag: None,
            before_keyboard: None,
            comes_back: false,
            scroll: ScrollHandle::new(),
            apart: None,
        }
    }

    /// It goes back to where it was when the keyboard of the phone leaves, as in Paseo's forms.
    pub(crate) const fn comes_back(mut self) -> Self {
        self.comes_back = true;
        self
    }

    pub(crate) const fn set_stops(&mut self, stops: Stops) {
        self.stops = stops;
    }

    /// `scroll` is of the part of the content that scrolls. It does so only while the sheet is as
    /// high as it can be.
    pub(crate) fn open(&mut self, scroll: ScrollHandle, cx: &mut Context<Self>) {
        self.scroll = scroll;
        self.goal = Goal::Lowest;
        self.shown = true;
        self.has_arrived = false;
        self.drag = None;
        self.before_keyboard = None;
        self.looked_at = self.now(cx);
        cx.notify();
    }

    /// What is in it now can scroll with something else than before.
    pub(crate) fn hold_by(&mut self, scroll: ScrollHandle, apart: Option<Bounds<Pixels>>) {
        self.scroll = scroll;
        self.apart = apart;
    }

    /// Before it has arrived, it does not go back but is gone in the next picture, as in the
    /// original. One that was dragged away leaves as it was thrown.
    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        if self.goal != Goal::Away && !self.has_arrived {
            self.motion = Motion::at(0.);
        }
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
        self.follow_keyboard(window);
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
        } else if self.goal != Goal::Away {
            self.has_arrived = true;
        } else if self.shown {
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

    /// It makes room for the keyboard of a phone.
    fn follow_keyboard(&mut self, window: &Window) {
        let has_keyboard = window.insets().ime.bottom > px(0.);
        match self.before_keyboard {
            _ if self.goal == Goal::Away => {}
            None if has_keyboard => {
                self.before_keyboard = Some(self.goal);
                self.goal = Goal::Highest;
            }
            Some(before) if !has_keyboard => {
                self.before_keyboard = None;
                if self.comes_back {
                    self.goal = before;
                }
            }
            Some(_) | None => {}
        }
    }

    fn is_dragged(&self) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|drag| drag.hold.is_followed())
    }

    /// After it was dragged away, but has to stay.
    fn come_back(&mut self, cx: &mut Context<Self>) {
        self.goal = Goal::Lowest;
        cx.notify();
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
            speed: Movements::new(),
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
        let speed = if cancelled { 0. } else { drag.speed.speed(now) };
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
        // It was moved on purpose since then.
        if self.before_keyboard.is_some() && self.goal != Goal::Away {
            self.before_keyboard = Some(self.goal);
        }
        cx.notify();
        true
    }

    fn is_apart(&self, place: Point<Pixels>) -> bool {
        self.apart.is_some_and(|apart| apart.contains(&place))
    }

    /// A finger, before anything in the sheet hears of it.
    fn hear_finger(
        &mut self,
        event: &ScrollEvent,
        (is_inside, on_handle): (bool, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_inside = is_inside && !self.is_apart(event.position);
        if event.source != ScrollSource::Touch {
            // A wheel does nothing while a finger would move the sheet.
            return is_inside && !self.is_highest();
        }
        let moved = event.delta.pixel_delta(px(1.));
        let up = -f32::from(moved.y);
        match event.touch_phase {
            TouchPhase::Started => {
                scroller::keep_all(cx);
                // One that goes sideways is for what is in the sheet.
                let is_sideways = moved.y == px(0.) && moved.x != px(0.);
                if is_inside && !is_sideways {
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

/// Draws `panel` over the whole window, with what `make` makes in it. In a sheet with two stops that
/// is as high as the sheet.
pub(crate) fn panel(
    panel: Entity<Panel>,
    name: Name,
    leave: Leave,
    make: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> Drawing {
    Drawing {
        panel,
        name,
        backdrop: BACKDROP,
        in_place: false,
        look: PLAIN,
        leave,
        make: Box::new(make),
    }
}

type Make = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

pub(crate) struct Drawing {
    panel: Entity<Panel>,
    name: Name,
    backdrop: Name,
    /// It is drawn where it is, and not over all that comes later.
    in_place: bool,
    look: Look,
    leave: Leave,
    make: Make,
}

impl Drawing {
    /// For something that is over everything already, and that tells what it is to screen readers.
    pub(crate) fn in_place(mut self, backdrop: Name) -> Self {
        self.backdrop = backdrop;
        self.in_place = true;
        self
    }

    /// Lighter than the chat, as the sheets of tool calls are.
    pub(crate) fn raised(mut self) -> Self {
        self.look = RAISED;
        self
    }
}

impl Element for Drawing {
    type RequestLayoutState = ();
    /// What is drawn in place.
    type PrepaintState = Option<[AnyElement; 2]>;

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
    ) -> Option<[AnyElement; 2]> {
        let area = window.viewport_size();
        let height = f32::from(area.height);
        let keyboard = window.insets().ime.bottom;
        let stops = self.panel.read(cx).stops;
        let content = (self.make)(window, cx);
        let mut body = div().w_full().flex().flex_col().child(content);
        let (lowest, highest) = match stops {
            Stops::Two(lowest, highest) => (lowest * height, highest * height),
            Stops::Tall(part) => (part * height, part * height),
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
        let (place, is_leaving) = self.panel.update(cx, |sheet, cx| {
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
            .named(names::SHEET_HANDLE)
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
            .when(!self.in_place, |frame| frame.role(Role::Dialog))
            .occlude()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_t(radius::XL2)
            .bg(if self.look.is_raised {
                theme.colors.surface2
            } else {
                theme.colors.surface0
            })
            .child(handle)
            .child(body);
        let leave = self.leave.clone();
        let behind = backdrop(self.backdrop.clone(), move |window, cx| {
            leave(window, cx);
        });
        let dimmed = self.look.dimmed * (place / lowest.max(1.)).clamp(0., 1.);
        let mut behind = div()
            .size_full()
            .bg(black().opacity(dimmed))
            .child(behind)
            .into_any_element();
        behind.layout_as_root(area.map(AvailableSpace::Definite), window, cx);
        let top = point(px(0.), area.height - px(place));
        let mut held = Held {
            sheet: (!is_leaving).then(|| self.panel.clone()),
            leave: self.leave.clone(),
            content: frame.into_any_element(),
        }
        .into_any_element();
        let own_size = size(area.width, own_height).map(AvailableSpace::Definite);
        held.layout_as_root(own_size, window, cx);
        shade(dimmed, cx);
        cover(
            Bounds::new(top, size(area.width, own_height)),
            radius::XL2,
            cx,
        );
        if self.in_place {
            behind.prepaint_at(Point::default(), window, cx);
            held.prepaint_at(top, window, cx);
            return Some([behind, held]);
        }
        window.defer_draw(behind, Point::default(), 1, None);
        window.defer_draw(held, top, 1, None);
        None
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        in_place: &mut Option<[AnyElement; 2]>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for element in in_place.iter_mut().flatten() {
            element.paint(window, cx);
        }
    }
}

/// Hears what holds the sheet before the content does.
struct Held {
    /// None while it leaves.
    sheet: Option<Entity<Panel>>,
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
            let holds_until = match sheet.read(cx).stops {
                Stops::Tall(_) => bounds.top() + HANDLE_HEIGHT + HEADER_HEIGHT,
                Stops::Two(..) | Stops::Content(_) => bounds.bottom(),
            };
            let place = move |at: Point<Pixels>, hitbox: &Hitbox, window: &Window| {
                let is_inside = at.y < holds_until && hitbox.is_hovered_at(at, window);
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
                    let is_away = own.read(cx).goal == Goal::Away;
                    if is_away && !leave(window, cx) {
                        own.update(cx, Panel::come_back);
                    }
                }
            });
            let (own, area) = (sheet.clone(), hitbox.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                let (is_inside, on_handle) = place(event.position, &area, window);
                if phase == DispatchPhase::Capture && is_inside && event.button == MouseButton::Left
                {
                    own.update(cx, |sheet, _| {
                        if !sheet.is_apart(event.position) {
                            sheet.hold(Some(event.position.y), on_handle);
                        }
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
                    let is_away = own.read(cx).goal == Goal::Away;
                    if is_away && !leave(window, cx) {
                        own.update(cx, Panel::come_back);
                    }
                }
            });
        }
        self.content.paint(window, cx);
    }
}
