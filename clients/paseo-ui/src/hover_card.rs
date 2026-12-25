//! Details of something, such as the numbers of a turn. A mouse gets them in a card beside it for as
//! long as it is on one of the two. A finger, which rests nowhere, gets them after a press: in a
//! narrow window from below, with a title.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, FocusHandle, Global, Pixels, Point, Role,
    SharedString, Size, Stateful, Subscription, Task, WeakEntity, Window, div, px,
};

use crate::control::{Ring, Stage, card, faded};
use crate::floating::{Align, Side, Spot, beside_made};
use crate::names::{Name, Named};
use crate::overlay;
use crate::pointer::Pointer;
use crate::popover::{Opens, Popover};
use crate::popup::is_compact;
use crate::theme::ActiveTheme;

const DISTANCE: Pixels = px(8.);
/// The mouse may leave both for so long, on its way from one to the other.
const GRACE: Duration = Duration::from_millis(100);

/// Where the details are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Around {
    /// In a card, which has no title or padding of its own.
    Card,
    /// In a sheet with the title and padding.
    Sheet,
}

type Content = Rc<dyn Fn(Around, &Window, &App) -> AnyElement>;
type Trigger = Box<dyn FnOnce(bool, &App) -> Stateful<Div>>;

/// Something with details.
#[derive(IntoElement)]
pub struct HoverCard {
    trigger: (Name, Trigger),
    card: Name,
    title: SharedString,
    align: Align,
    ring: Ring,
    content: Content,
}

impl HoverCard {
    /// `trigger` has the first name, and is told whether the details are to see. `card` is the name
    /// of what they are in.
    pub fn new(
        name: Name,
        card: Name,
        title: impl Into<SharedString>,
        trigger: impl FnOnce(bool, &App) -> Stateful<Div> + 'static,
        content: impl Fn(Around, &Window, &App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            trigger: (name, Box::new(trigger)),
            card,
            title: title.into(),
            align: Align::Center,
            ring: Ring::Around(px(0.)),
            content: Rc::new(content),
        }
    }

    #[must_use]
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    #[must_use]
    pub fn ring(mut self, ring: Ring) -> Self {
        self.ring = ring;
        self
    }
}

impl RenderOnce for HoverCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if is_compact(window) {
            self.draw_with_sheet(window, cx).into_any_element()
        } else {
            self.draw_with_card(window, cx).into_any_element()
        }
    }
}

/// What a press opens. Its content is the newest one, also while it is open.
struct Pressed {
    popover: Entity<Popover>,
    content: Rc<RefCell<Content>>,
}

/// What is in the sheet.
struct Page(Rc<RefCell<Content>>);

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.0.borrow().clone();
        div().p_6().child(content(Around::Sheet, window, cx))
    }
}

impl HoverCard {
    fn draw_with_sheet(self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let Self {
            trigger: (name, trigger),
            card,
            title,
            content,
            ..
        } = self;
        let key = Name::of(name.as_str(), "press").shared();
        let first = content.clone();
        let state = window.use_keyed_state(key, cx, |_, cx| {
            let content = Rc::new(RefCell::new(first));
            let shown = content.clone();
            let make = move |_: &mut Window, _: &mut Context<Page>| Page(shown.clone());
            let popover = cx.new(|cx| Popover::details(card, title, Opens::Above, make, cx));
            cx.observe(&popover, |_, _, cx| cx.notify()).detach();
            Pressed { popover, content }
        });
        let state = state.read(cx);
        state.content.replace(content);
        let popover = state.popover.clone();
        let is_open = popover.read(cx).is_open();
        trigger(is_open, cx)
            .relative()
            .role(Role::Button)
            .cursor_pointer()
            .child(popover.clone())
            .on_click(move |_, window, cx| {
                popover.update(cx, |popover, cx| popover.open(window, cx));
            })
    }

    fn draw_with_card(self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let Self {
            trigger: (name, trigger),
            card: card_name,
            title,
            align,
            ring,
            content,
        } = self;
        let key = Name::of(name.as_str(), "card").shared();
        let state = window.use_keyed_state(key, cx, State::new);
        let State {
            focus,
            stage,
            has_keyboard,
            ..
        } = state.read(cx);
        let ring = has_keyboard.then(|| ring.draw(cx.theme())).flatten();
        let leaving = stage.read(cx).shown();
        let hears = |part| {
            let state = state.clone();
            move |is_over: &bool, window: &mut Window, cx: &mut App| {
                if Pointer::of(cx).is_finger() {
                    return;
                }
                let (is_over, mouse) = (*is_over, window.mouse_position());
                state.update(cx, |state, cx| state.hover(part, is_over, mouse, cx));
            }
        };
        let trigger = trigger(leaving == Some(false), cx)
            .track_focus(focus)
            .relative()
            .children(ring)
            .on_hover(hears(Part::Trigger));
        // A finger rests nowhere, so it presses.
        let is_finger = Pointer::of(cx).is_finger();
        let trigger = trigger.when(is_finger, |trigger| {
            let state = state.clone();
            trigger.on_click(move |_, _, cx| state.update(cx, State::press))
        });
        // Escape leaves the keys here, so they can open it again.
        let trigger = trigger.when(!is_finger, |trigger| {
            let state = state.clone();
            trigger.on_key_down(move |event, _, cx| {
                let keys = &event.keystroke;
                let opens = matches!(&*keys.key, "enter" | "space" | "down");
                if opens && !keys.modifiers.modified() {
                    state.update(cx, State::open);
                    cx.stop_propagation();
                }
            })
        });
        let Some(is_leaving) = leaving else {
            return trigger;
        };
        let bridge = div()
            .absolute()
            .top(-DISTANCE)
            .bottom(-DISTANCE)
            .w_full()
            .left_0()
            .named(Name::of(name.as_str(), "bridge"))
            .on_hover(hears(Part::Bridge));
        let spot = Spot {
            align,
            ..Spot::centered(Side::Top, DISTANCE)
        };
        let over_card = hears(Part::Card);
        let shown = beside_made(spot, move |anchor, window, cx| {
            state.update(cx, |state, cx| state.look_at(anchor, window, cx));
            let pressed = state.clone();
            let whole = card(card_name, cx.theme())
                .role(Role::Dialog)
                .aria_label(title)
                .occlude()
                .on_hover(over_card)
                .when(is_finger, |card| {
                    card.on_mouse_down_out(move |event, _, cx| {
                        // A press on the trigger closes it when the finger is up again.
                        if !anchor.contains(&event.position) {
                            pressed.update(cx, State::close);
                        }
                    })
                })
                .child(content(Around::Card, window, cx));
            faded(whole, is_leaving).into_any_element()
        });
        trigger.child(bridge).child(shown)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Trigger,
    Bridge,
    Card,
}

struct State {
    focus: FocusHandle,
    has_keyboard: bool,
    stage: Entity<Stage>,
    /// Where the mouse is.
    over: Vec<Part>,
    grace: Option<Task<()>>,
    /// Escape closed it, and the mouse is still on the trigger.
    is_dismissed: bool,
    /// Where the trigger was when the card came.
    anchor: Option<Bounds<Pixels>>,
    /// How large the window was then.
    size: Size<Pixels>,
    _escape: Option<Subscription>,
    _heard: [Subscription; 4],
}

/// There is one card at a time.
struct Current(WeakEntity<State>);

impl Global for Current {}

impl State {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_index(0).tab_stop(true);
        let stage = cx.new(|_| Stage::Hidden);
        // The first two run while the window draws, when a change would not be noticed.
        let heard = [
            cx.on_focus(&focus, window, |_, window, cx| {
                cx.defer_in(window, |state, window, cx| {
                    state.has_keyboard = window.last_input_was_keyboard();
                    cx.notify();
                    if state.has_keyboard {
                        state.open(cx);
                    }
                });
            }),
            cx.on_blur(&focus, window, |_, window, cx| {
                cx.defer_in(window, |state, _, cx| {
                    if std::mem::take(&mut state.has_keyboard) {
                        state.wait_to_close(cx);
                    }
                });
            }),
            cx.observe(&stage, |_, _, cx| cx.notify()),
            overlay::on_open(cx, Self::close),
        ];
        Self {
            focus,
            has_keyboard: false,
            stage,
            over: vec![],
            grace: None,
            is_dismissed: false,
            anchor: None,
            size: Size::default(),
            _escape: None,
            _heard: heard,
        }
    }

    fn is_open(&self, cx: &App) -> bool {
        self.stage.read(cx).shown() == Some(false)
    }

    fn hover(&mut self, part: Part, is_over: bool, mouse: Point<Pixels>, cx: &mut Context<Self>) {
        // After a key GPUI tells that the mouse left and came again, though it only moved.
        self.is_dismissed &= self.anchor.is_some_and(|anchor| anchor.contains(&mouse));
        if self.is_dismissed {
            return;
        }
        self.over.retain(|other| *other != part);
        if is_over {
            self.over.push(part);
            self.grace = None;
            if part == Part::Trigger {
                self.open(cx);
            }
        } else if self.over.is_empty() {
            self.wait_to_close(cx);
        }
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        self.grace = None;
        if self.is_open(cx) {
            return;
        }
        let own = cx.weak_entity();
        if let Some(Current(other)) = cx.try_global::<Current>()
            && *other != own
        {
            // It may be gone already.
            let _ = other.clone().update(cx, Self::close);
        }
        cx.set_global(Current(own.clone()));
        self.anchor = None;
        // Escape means the card, and not the agent that works.
        self._escape = Some(cx.intercept_keystrokes(move |event, _, cx| {
            if event.keystroke.key == "escape" {
                let _ = own.update(cx, |state, cx| {
                    state.is_dismissed = state.over.contains(&Part::Trigger);
                    state.close(cx);
                    cx.stop_propagation();
                });
            }
        }));
        self.stage
            .update(cx, |stage, cx| stage.enter(Duration::ZERO, cx));
    }

    fn press(&mut self, cx: &mut Context<Self>) {
        if self.is_open(cx) {
            self.close(cx);
        } else {
            self.open(cx);
        }
    }

    fn wait_to_close(&mut self, cx: &mut Context<Self>) {
        if self.has_keyboard || !self.over.is_empty() || !self.is_open(cx) {
            return;
        }
        let wait = cx.background_executor().timer(GRACE);
        self.grace = Some(cx.spawn(async move |state, cx| {
            wait.await;
            let _ = state.update(cx, Self::close);
        }));
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.grace = None;
        self._escape = None;
        // What goes can't tell that the mouse left it.
        self.over.clear();
        self.stage.update(cx, Stage::leave);
    }

    /// It does not follow a trigger that scrolls away, and does not stay in a window that gets
    /// another size.
    fn look_at(&mut self, anchor: Bounds<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if !self.is_open(cx) {
            return;
        }
        let size = window.viewport_size();
        if self.anchor.is_none() {
            (self.anchor, self.size) = (Some(anchor), size);
        }
        if (self.anchor, self.size) != (Some(anchor), size) {
            cx.defer(|cx| {
                if let Some(Current(own)) = cx.try_global::<Current>() {
                    let _ = own.clone().update(cx, Self::close);
                }
            });
        }
    }
}
