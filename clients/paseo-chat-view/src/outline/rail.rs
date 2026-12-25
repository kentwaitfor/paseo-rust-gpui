//! What the user does with the ticks beside a chat. The ones near the mouse grow, and show the start of their prompt, or
//! the list of all.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, Pixels, Point, ScrollDelta, ScrollEvent,
    ScrollHandle, Subscription, Task, Window, point, px,
};
use paseo_chat::outline::{self, Intent, LINE, Prompt, Ticks};
use paseo_ui::overlay::Overlay;

use super::glide::{Glide, Mark};
use super::place::Room;

/// The mouse may leave the list for so long, on its way back.
const GRACE: Duration = Duration::from_millis(160);

/// The user wants to see the prompt with this number.
pub(crate) struct Jump(pub(crate) i64);

pub(crate) struct Rail {
    pub(super) prompts: Arc<[Prompt]>,
    /// The number of the row at the top of the chat.
    reading: Option<i64>,
    /// The ticks where the mouse and the keyboard are.
    hovered: Option<usize>,
    focused: Option<usize>,
    intent: Intent,
    over: Over,
    pub(super) list: Option<List>,
    pub(super) marks: Vec<Glide<Mark>>,
    pub(super) focus: Vec<(FocusHandle, [Subscription; 2])>,
    steady: Box<dyn Fn(&App) -> Duration>,
    /// Of the chat, when it was last drawn.
    pub(super) height: Pixels,
    active: Option<Subscription>,
    _wake: Option<Task<()>>,
}

/// Where the mouse was last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Over {
    Nothing,
    /// The ticks, or the room above and below them.
    Rail(Option<usize>),
    List,
}

/// The open list of a long chat.
pub(super) struct List {
    pub(super) scroll: ScrollHandle,
    pub(super) glide: Option<Glide<Pixels>>,
    /// It goes where the ticks say, and not where the user scrolls to.
    pub(super) follows: bool,
    closing: Option<Task<()>>,
    _open: Overlay,
    _escape: Subscription,
}

impl EventEmitter<Jump> for Rail {}

impl Rail {
    pub(super) fn new(cx: &Context<Self>) -> Self {
        let made = cx.background_executor().now();
        Self {
            steady: Box::new(move |cx| cx.background_executor().now() - made),
            prompts: Arc::default(),
            reading: None,
            hovered: None,
            focused: None,
            intent: Intent::default(),
            over: Over::Nothing,
            list: None,
            marks: vec![],
            focus: vec![],
            height: px(0.),
            active: None,
            _wake: None,
        }
    }

    pub(super) fn show(&mut self, prompts: Arc<[Prompt]>, cx: &mut Context<Self>) {
        if self.prompts == prompts {
            return;
        }
        let before = self.ticks();
        self.prompts = prompts;
        if before.has_list() != self.ticks().has_list() {
            self.leave(cx);
        }
        self.aim(cx);
        cx.notify();
    }

    /// The user reads the row with this number.
    pub(super) fn read(&mut self, reading: Option<i64>, cx: &mut Context<Self>) {
        let before = self.current();
        self.reading = reading;
        if self.current() != before {
            self.aim(cx);
            cx.notify();
        }
    }

    /// Nobody points at it any more, such as when the chat is not to see.
    pub(crate) fn leave(&mut self, cx: &mut Context<Self>) {
        self.intent.leave();
        self.wait_for_intent(cx);
        self.over = Over::Nothing;
        self.hovered = None;
        self.focused = None;
        self.list = None;
        cx.notify();
    }

    pub(super) fn ticks(&self) -> Ticks {
        Ticks::of(self.prompts.len())
    }

    pub(super) fn room(&self) -> Room {
        Room::new(self.height, self.ticks())
    }

    /// The prompt that the user reads, or whose answer.
    pub(super) fn current(&self) -> Option<usize> {
        outline::current(&self.prompts, self.reading)
    }

    pub(super) fn attention(&self) -> Option<usize> {
        self.hovered.or(self.focused)
    }

    pub(super) fn now(&self, cx: &App) -> Duration {
        (self.steady)(cx)
    }

    fn wait_for_intent(&mut self, cx: &mut Context<Self>) {
        self._wake = self.intent.wake_at().map(|at| {
            let wait = cx
                .background_executor()
                .timer(at.saturating_sub(self.now(cx)));
            cx.spawn(async move |rail, cx| {
                wait.await;
                let _ = rail.update(cx, |rail, cx| {
                    if let Some(tick) = rail.intent.wake(rail.now(cx)) {
                        rail.point_at(tick, cx);
                    }
                });
            })
        });
    }

    /// The mouse wants to know more about a tick.
    fn point_at(&mut self, tick: usize, cx: &mut Context<Self>) {
        self.hovered = Some(tick);
        if self.ticks().has_list() {
            self.open(cx);
        }
        cx.notify();
    }

    /// Opens the list, or lets it follow the ticks again.
    fn open(&mut self, cx: &mut Context<Self>) {
        if let Some(list) = &mut self.list {
            list.follows = true;
            list.closing = None;
            return self.aim(cx);
        }
        let own = cx.weak_entity();
        // Escape means the list, and not the agent that works.
        let escape = cx.intercept_keystrokes(move |event, _, cx| {
            if event.keystroke.key == "escape" {
                let _ = own.update(cx, Self::leave);
                cx.stop_propagation();
            }
        });
        let scroll = ScrollHandle::new();
        scroll.set_offset(point(px(0.), -self.wanted()));
        self.list = Some(List {
            scroll,
            glide: None,
            follows: true,
            closing: None,
            _open: Overlay::new(cx),
            _escape: escape,
        });
        cx.notify();
    }

    /// Where the list has to be for the tick with the attention, or for what the user reads.
    fn wanted(&self) -> Pixels {
        let height = self.room().list().size.height.into();
        let ticks = self.ticks();
        px(match self.attention() {
            Some(tick) => ticks.list_at(tick, height),
            None => ticks.list_at_prompt(self.current().unwrap_or_default(), height),
        })
    }

    fn aim(&mut self, cx: &mut Context<Self>) {
        let (wanted, now) = (self.wanted(), self.now(cx));
        let Some(list) = self.list.as_mut().filter(|list| list.follows) else {
            return;
        };
        let at = -list.scroll.offset().y;
        let goal = list.glide.as_ref().map_or(at, |glide| glide.to);
        if (goal - wanted).abs() < px(1.) {
            return;
        }
        if cx.reduce_motion() {
            list.scroll.set_offset(point(px(0.), -wanted));
        } else {
            list.glide = Some(Glide::scroll(at, wanted, now));
        }
        cx.notify();
    }

    /// The user moves the list.
    fn hold(&mut self, cx: &mut Context<Self>) {
        if let Some(list) = &mut self.list {
            list.follows = false;
            list.closing = None;
            list.glide = None;
        }
        self.hovered = None;
        cx.notify();
    }

    fn wait_to_close(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.list.as_mut().filter(|list| list.closing.is_none()) else {
            return;
        };
        let wait = cx.background_executor().timer(GRACE);
        list.closing = Some(cx.spawn(async move |rail, cx| {
            wait.await;
            let _ = rail.update(cx, Self::leave);
        }));
    }

    pub(super) fn mouse_moved(&mut self, at: Point<Pixels>, over: Over, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.over, over);
        let keeps_list = self.room().keeps_list(at);
        if let Some(list) = &mut self.list {
            if !keeps_list {
                return self.wait_to_close(cx);
            }
            list.closing = None;
            match over {
                Over::Rail(Some(tick)) if before != over => self.point_at(tick, cx),
                Over::List if before != over => self.hold(cx),
                _ => {}
            }
            return;
        }
        let Over::Rail(tick) = over else {
            if matches!(before, Over::Rail(_)) {
                self.leave_ticks(cx);
            }
            return;
        };
        let (now, at) = (self.now(cx), outline_point(at));
        if !matches!(before, Over::Rail(_)) {
            self.intent.enter(at);
        }
        if let Some(tick) = tick.filter(|_| before != over)
            && self.intent.point_at(tick, now)
        {
            self.point_at(tick, cx);
        }
        self.intent.move_to(at, now);
        self.wait_for_intent(cx);
    }

    fn leave_ticks(&mut self, cx: &mut Context<Self>) {
        self.intent.leave();
        self.wait_for_intent(cx);
        self.hovered = None;
        cx.notify();
    }

    /// The mouse left the window, or the window is not in front any more.
    pub(super) fn leave_window(&mut self, cx: &mut Context<Self>) {
        self.over = Over::Nothing;
        if self.ticks().has_list() {
            self.wait_to_close(cx);
        } else {
            self.focused = None;
            self.leave_ticks(cx);
        }
    }

    pub(super) fn scrolled(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(list) = &self.list else { return };
        let by = match event.delta {
            ScrollDelta::Pixels(by) => by.y,
            ScrollDelta::Lines(by) => px(by.y * LINE),
        };
        let most = list.scroll.max_offset().y;
        let at = (list.scroll.offset().y + by).clamp(-most, px(0.));
        list.scroll.set_offset(point(px(0.), at));
        self.hold(cx);
    }

    pub(super) fn press(&mut self, tick: usize, event: &ClickEvent, cx: &mut Context<Self>) {
        let ticks = self.ticks();
        if ticks.has_list() && matches!(event, ClickEvent::Touch(_)) {
            self.intent.leave();
            self.wait_for_intent(cx);
            return self.point_at(tick, cx);
        }
        let goal = ticks.goal(tick).and_then(|prompt| self.prompts.get(prompt));
        if let Some(prompt) = goal {
            cx.emit(Jump(prompt.seq));
        }
        if ticks.has_list() {
            self.leave(cx);
        } else {
            self.focused = None;
            cx.notify();
        }
    }

    pub(super) fn choose(&mut self, seq: i64, cx: &mut Context<Self>) {
        cx.emit(Jump(seq));
        self.leave(cx);
    }

    fn focus_moved(&mut self, tick: usize, is_here: bool, cx: &mut Context<Self>) {
        if is_here {
            self.focused = Some(tick);
            if self.ticks().has_list() {
                self.open(cx);
            }
        } else {
            self.focused.take_if(|own| *own == tick);
        }
        cx.notify();
    }

    pub(super) fn follow_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.active.get_or_insert_with(|| {
            cx.observe_window_activation(window, |rail, window, cx| {
                if !window.is_window_active() {
                    rail.leave_window(cx);
                }
            })
        });
        for tick in self.focus.len()..self.ticks().count() {
            let focus = cx.focus_handle();
            // They run while the window draws, when a change would not be noticed.
            let heard = [
                cx.on_focus(&focus, window, move |_, window, cx| {
                    cx.defer_in(window, move |rail, window, cx| {
                        if window.last_input_was_keyboard() {
                            rail.focus_moved(tick, true, cx);
                        }
                    });
                }),
                cx.on_blur(&focus, window, move |_, window, cx| {
                    cx.defer_in(window, move |rail, _, cx| {
                        rail.focus_moved(tick, false, cx);
                    });
                }),
            ];
            self.focus.push((focus, heard));
        }
    }
}

fn outline_point(at: Point<Pixels>) -> outline::Point {
    outline::Point {
        x: at.x.as_f32(),
        y: at.y.as_f32(),
    }
}
