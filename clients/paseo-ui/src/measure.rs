//! Answers a program that measures the app, which is `parity/src/port-speed.ts`. Each line that it
//! writes to the app is a wish, and each answer is a line of JSON. Times are in milliseconds, and
//! moments count from 1970 on.
//!
//! | Wish | Answer |
//! | --- | --- |
//! | none | `{"painted":…}`, when the first picture is drawn |
//! | `wait <name>` | `{"shown":…}`, when something is drawn whose name begins like that |
//! | `click <name>` | `{"clicked":…}`, after the same and a click in the middle of it |
//! | `press <keys>` | `{"pressed":…}`, after keys such as `secondary-k`, which has the command key on a Mac |
//! | `type <text>` | `{"typed":[…]}`, how long each letter took until it was drawn |
//! | `frames` | `{"counts":…}`, from when on it counts pictures |
//! | `stop` | `{"frames":[…]}`, when each picture since then began, or `{"behind":true}` |
//!
//! Behind other windows GPUI draws less often, so nothing is measured there.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui::{
    App, AsyncWindowContext, Bounds, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, ScrollHandle, Window,
};
use serde_json::{Value, json};

use crate::names::Name;

/// Between two letters. A fast person needs that long.
const LETTER_EVERY: Duration = Duration::from_millis(80);
/// How often it looks whether something has happened.
const LOOK_EVERY: Duration = Duration::from_millis(1);

thread_local! {
    /// How the name begins that has to be drawn, and what learns where it is.
    static AWAITED: RefCell<Option<(String, ScrollHandle)>> = const { RefCell::new(None) };
}

/// Something with this name is part of the next picture. If it is awaited, it has to be tracked by
/// what this returns, which is how GPUI tells where an element is.
pub(crate) fn drawn(name: &Name) -> Option<ScrollHandle> {
    AWAITED.with_borrow_mut(|awaited| {
        let is_it = |(start, _): &mut (String, ScrollHandle)| name.as_str().starts_with(&**start);
        awaited.take_if(is_it).map(|(_, place)| place)
    })
}

/// Starts to answer for this window.
pub(crate) fn listen(window: &Window, cx: &App) {
    let answers = async |cx: &mut AsyncWindowContext| {
        let first = after_picture(cx).await;
        say(&json!({ "painted": first }));
        let mut frames = Frames::default();
        while let Some(wish) = next_wish(cx).await {
            let answer = answer(&wish, &mut frames, cx).await;
            say(&answer.unwrap_or_else(|| json!({ "unknown": wish })));
        }
    };
    window.spawn(cx, answers).detach();
}

/// `None` when nobody can ask any more.
async fn next_wish(cx: &AsyncWindowContext) -> Option<String> {
    let read = async {
        let mut line = String::new();
        let length = std::io::stdin().read_line(&mut line).ok()?;
        (length > 0).then(|| line.trim_end_matches('\n').to_owned())
    };
    cx.background_executor().spawn(read).await
}

async fn answer(wish: &str, frames: &mut Frames, cx: &mut AsyncWindowContext) -> Option<Value> {
    let (what, more) = wish.split_once(' ').unwrap_or((wish, ""));
    Some(match what {
        "wait" => {
            find(more, cx).await?;
            json!({ "shown": now() })
        }
        "click" => {
            let position = find(more, cx).await?.center();
            let button = MouseButton::Left;
            let press = move |window: &mut Window, cx: &mut App| {
                let events = [
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        ..MouseMoveEvent::default()
                    }),
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position,
                        click_count: 1,
                        ..MouseDownEvent::default()
                    }),
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position,
                        click_count: 1,
                        ..MouseUpEvent::default()
                    }),
                ];
                for event in events {
                    window.dispatch_event(event, cx);
                }
            };
            cx.update(press).ok()?;
            json!({ "clicked": now() })
        }
        "press" => {
            for key in more.split(' ') {
                let press = |window: &mut Window, cx: &mut App| {
                    let key = Keystroke::parse_with_os(key, cx.platform_info().os).ok()?;
                    window.dispatch_keystroke(key, cx);
                    Some(())
                };
                cx.update(press).ok()??;
            }
            json!({ "pressed": now() })
        }
        "type" => {
            let mut took = vec![];
            for letter in more.chars() {
                cx.background_executor().timer(LETTER_EVERY).await;
                let from = now();
                let press = |window: &mut Window, cx: &mut App| {
                    window.dispatch_keystroke(key_of(letter), cx)
                };
                // Without a field that takes it, there is nothing to measure.
                cx.update(press).ok().filter(|is_taken| *is_taken)?;
                took.push(after_picture(cx).await - from);
            }
            json!({ "typed": took })
        }
        "frames" => {
            *frames = Frames::count(cx);
            json!({ "counts": now() })
        }
        "stop" => match std::mem::take(frames).stop() {
            Some(began) => json!({ "frames": began }),
            None => json!({ "behind": true }),
        },
        _ => return None,
    })
}

/// Waits until something is drawn whose name begins like that, and tells where it is.
async fn find(name: &str, cx: &mut AsyncWindowContext) -> Option<Bounds<Pixels>> {
    let place = ScrollHandle::new();
    AWAITED.set(Some((name.to_owned(), place.clone())));
    cx.update(|window, _| window.refresh()).ok()?;
    while AWAITED.with_borrow(Option::is_some) {
        pause(cx).await;
    }
    // Nothing else runs while a picture is drawn, so it is over now.
    Some(place.bounds())
}

fn key_of(letter: char) -> Keystroke {
    let key = if letter == ' ' {
        "space".into()
    } else {
        letter.to_string()
    };
    Keystroke {
        key,
        key_char: Some(letter.into()),
        ..Keystroke::default()
    }
}

/// When the next picture is drawn, with all that has changed until now.
async fn after_picture(cx: &mut AsyncWindowContext) -> f64 {
    let done = Rc::new(Cell::new(None));
    let tell = Rc::clone(&done);
    cx.on_next_frame(move |_, cx| {
        // This runs before the picture is drawn, and what it starts here runs after that.
        cx.spawn(async move |_| tell.set(Some(now()))).detach();
    });
    loop {
        if let Some(at) = done.get() {
            return at;
        }
        pause(cx).await;
    }
}

async fn pause(cx: &AsyncWindowContext) {
    cx.background_executor().timer(LOOK_EVERY).await;
}

/// When the pictures began, as a web page learns it from `requestAnimationFrame`.
#[derive(Clone, Default)]
struct Frames {
    began: Rc<RefCell<Vec<f64>>>,
    is_over: Rc<Cell<bool>>,
    was_behind: Rc<Cell<bool>>,
}

impl Frames {
    fn count(cx: &mut AsyncWindowContext) -> Self {
        let frames = Self::default();
        let counted = frames.clone();
        cx.on_next_frame(move |window, _| counted.note(window));
        frames
    }

    fn stop(self) -> Option<Vec<f64>> {
        self.is_over.set(true);
        (!self.was_behind.get()).then(|| self.began.take())
    }

    fn note(self, window: &Window) {
        if self.is_over.get() {
            return;
        }
        self.began.borrow_mut().push(now());
        if !window.is_window_active() {
            self.was_behind.set(true);
        }
        window.on_next_frame(move |window, _| self.note(window));
    }
}

fn now() -> f64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.unwrap_or_default().as_secs_f64() * 1000.
}

#[expect(clippy::print_stdout, reason = "the program that measures reads it")]
fn say(answer: &Value) {
    println!("{answer}");
}
