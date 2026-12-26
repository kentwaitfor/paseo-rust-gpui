//! The keys of the window: they go to the shortcuts before anything in it hears them.
//!
//! Whatever does something with [`answer`] says what it can do at the moment. The last one that said
//! so is asked first.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyWindowHandle, App, Context, Entity, Global, KeyContext, KeyDownEvent, Keystroke,
    KeystrokeEvent, Modifiers, WeakEntity, Window,
};
use paseo_shortcuts::{Action, Digit, Focus, Press, Run, Situation};

use super::{Numbers, ShortcutStore, numbers, platform, pressed};

/// What is around whatever has the focus, by the names of the key contexts.
pub const TERMINAL: &str = "Terminal";
pub const MESSAGE_INPUT: &str = "MessageInput";
pub const COMMAND_CENTER: &str = "CommandCenter";
pub const TEXT_FIELD: &str = "TextField";
/// It gets its keys before the shortcuts, and gives those that it has no use for to [`run_unused`].
pub const WEB_PAGE: &str = "WebPage";

/// Something in a window that does what shortcuts are for.
pub trait Answers: Sized + 'static {
    /// Whether it could do this now.
    fn can_run(&self, action: Action, window: &Window, cx: &App) -> bool;

    /// Does it. False if there was nothing to do, and then the next one is asked.
    fn run(
        &mut self,
        action: Action,
        digit: Option<Digit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool;

    /// The keys for this were pressed, and it is done.
    fn pressed(&mut self, _: Action, _: &mut Context<Self>) {}

    /// Takes a key before all shortcuts, such as while something of its own is open. True if nobody
    /// else gets it.
    fn hear_first(&mut self, _: &Press, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    /// Other modifiers are held now.
    fn hold(&mut self, _: Modifiers, _: &mut Window, _: &mut Context<Self>) {}
}

/// From now on, `view` does what it can when the keys of this window are pressed, as long as it is
/// there.
pub fn answer<V: Answers>(view: &Entity<V>, window: &Window, cx: &App) {
    let keys = cx.global::<WindowKeys>();
    let own = Rc::new(One {
        view: view.downgrade(),
        window: window.window_handle(),
    });
    let mut all = keys.answering.borrow_mut();
    all.retain(|other| other.is_there());
    all.insert(0, own);
}

/// Does what the shortcut would do, such as after a press on a button. False if nobody can.
///
/// Whoever answers must not be in use.
pub fn run(action: Action, window: &mut Window, cx: &mut App) -> bool {
    let all = answering(window, cx);
    all.iter().any(|own| own.run(action, None, window, cx))
}

/// What a key means to something that only knows a few shortcuts, such as while it is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Own {
    Runs(Action),
    /// It may be the first of several.
    Waits,
    Passes,
}

/// Looks only at the shortcuts of `actions`, wherever the focus is.
pub fn find_own(press: &Press, actions: &[Action], cx: &mut App) -> Own {
    let now = Situation {
        platform: platform(cx),
        focus: Focus::Other,
        has_command_center: false,
    };
    let (shortcuts, time) = (ShortcutStore::of(cx).shortcuts().clone(), time(cx));
    let is_own = |action| actions.contains(&action);
    let found = shortcuts.read(cx).find(press, &now, time, is_own);
    let own = found.runs.iter().find(|run| is_own(run.action));
    let own = own.map(|run| run.action);
    shortcuts.update(cx, |shortcuts, _| {
        shortcuts.start_over();
        match own {
            Some(action) => Own::Runs(action),
            None if shortcuts.wait_for(found) => Own::Waits,
            None => Own::Passes,
        }
    })
}

fn time(cx: &App) -> Duration {
    (cx.global::<WindowKeys>().time)(cx)
}

struct WindowKeys {
    answering: RefCell<Vec<Rc<dyn Answering>>>,
    /// What runs once it is clear that the key was not held.
    due: RefCell<Option<Due>>,
    /// What runs if nothing in the window has a use for the key.
    left_over: RefCell<Option<Run>>,
    /// Since the app started.
    time: Box<dyn Fn(&App) -> Duration>,
}

type Due = Box<dyn FnOnce(&mut Window, &mut App)>;

impl Global for WindowKeys {}

/// It needs the store.
pub(super) fn init(cx: &mut App) {
    let started = cx.background_executor().now();
    cx.set_global(WindowKeys {
        answering: RefCell::default(),
        due: RefCell::default(),
        left_over: RefCell::default(),
        time: Box::new(move |cx| cx.background_executor().now() - started),
    });
    cx.intercept_keystrokes(|event, window, cx| {
        if hear(event, window, cx) {
            cx.stop_propagation();
        }
    })
    .detach();
    // GPUI only tells of those that nothing in the window took.
    cx.observe_keystrokes(|event, window, cx| {
        let run = cx.global::<WindowKeys>().left_over.take();
        if let Some(run) = run.filter(|_| event.action.is_none()) {
            do_it(&run, window, cx);
        }
    })
    .detach();
}

trait Answering {
    fn is_there(&self) -> bool;
    fn is_in(&self, window: AnyWindowHandle) -> bool;
    fn can_run(&self, action: Action, window: &Window, cx: &App) -> bool;
    fn run(&self, action: Action, digit: Option<Digit>, window: &mut Window, cx: &mut App) -> bool;
    fn pressed(&self, action: Action, cx: &mut App);
    fn hear_first(&self, press: &Press, window: &mut Window, cx: &mut App) -> bool;
    fn hold(&self, now: Modifiers, window: &mut Window, cx: &mut App);
}

struct One<V> {
    view: WeakEntity<V>,
    window: AnyWindowHandle,
}

impl<V: Answers> Answering for One<V> {
    fn is_there(&self) -> bool {
        self.view.upgrade().is_some()
    }

    fn is_in(&self, window: AnyWindowHandle) -> bool {
        self.window == window
    }

    fn can_run(&self, action: Action, window: &Window, cx: &App) -> bool {
        let view = self.view.upgrade();
        view.is_some_and(|view| view.read(cx).can_run(action, window, cx))
    }

    fn run(&self, action: Action, digit: Option<Digit>, window: &mut Window, cx: &mut App) -> bool {
        let run = |view: &mut V, cx: &mut Context<V>| {
            view.can_run(action, window, cx) && view.run(action, digit, window, cx)
        };
        self.view.update(cx, run).unwrap_or(false)
    }

    fn pressed(&self, action: Action, cx: &mut App) {
        // It may have gone.
        let _ = self.view.update(cx, |view, cx| view.pressed(action, cx));
    }

    fn hear_first(&self, press: &Press, window: &mut Window, cx: &mut App) -> bool {
        let hear = |view: &mut V, cx: &mut Context<V>| view.hear_first(press, window, cx);
        self.view.update(cx, hear).unwrap_or(false)
    }

    fn hold(&self, now: Modifiers, window: &mut Window, cx: &mut App) {
        // It may have gone.
        let _ = self.view.update(cx, |view, cx| view.hold(now, window, cx));
    }
}

fn answering(window: &Window, cx: &App) -> Vec<Rc<dyn Answering>> {
    let all = cx.global::<WindowKeys>().answering.borrow();
    let own = all.iter().filter(|own| own.is_in(window.window_handle()));
    own.cloned().collect()
}

fn situation(contexts: &[KeyContext], cx: &App) -> Situation {
    let is_in = |name| contexts.iter().any(|context| context.contains(name));
    // It keeps the focus as long as it is open.
    let has_command_center = is_in(COMMAND_CENTER);
    Situation {
        platform: platform(cx),
        focus: if is_in(TERMINAL) {
            Focus::Terminal
        } else if has_command_center {
            Focus::CommandCenter
        } else if is_in(MESSAGE_INPUT) {
            Focus::MessageInput
        } else if is_in(TEXT_FIELD) {
            Focus::Editable
        } else if is_in(WEB_PAGE) {
            Focus::Browser
        } else {
            Focus::Other
        },
        has_command_center,
    }
}

/// True if nothing in the window gets the key any more.
fn hear(event: &KeystrokeEvent, window: &mut Window, cx: &mut App) -> bool {
    cx.global::<WindowKeys>().left_over.take();
    // Nothing else goes on before a question has its answer.
    let press = pressed(&event.keystroke, window.modifiers());
    let Some(press) = press.filter(|_| !window.has_active_prompt()) else {
        return false;
    };
    let all = answering(window, cx);
    if all.iter().any(|own| own.hear_first(&press, window, cx)) {
        return true;
    }
    let store = ShortcutStore::of(cx);
    if store.is_recording() {
        return false;
    }
    let now = situation(&event.context_stack, cx);
    if now.focus == Focus::Browser {
        return false;
    }
    let shortcuts = store.shortcuts();
    let time = time(cx);
    let can_run = |action| all.iter().any(|own| own.can_run(action, window, cx));
    let found = shortcuts.read(cx).find(&press, &now, time, can_run);
    shortcuts.update(cx, |shortcuts, _| shortcuts.start_over());
    for run in &found.runs {
        let can_run = || all.iter().any(|own| own.can_run(run.action, window, cx));
        if run.passes {
            if can_run() {
                cx.global::<WindowKeys>().left_over.replace(Some(*run));
                return false;
            }
        } else if run.is_once {
            if can_run() {
                let run = *run;
                unless_held(window, cx, move |window, cx| {
                    do_it(&run, window, cx);
                });
                return true;
            }
        } else if do_it(run, window, cx) {
            return true;
        }
    }
    shortcuts.update(cx, |shortcuts, _| shortcuts.wait_for(found))
}

/// Does what a key is for that the web page with the focus has no use for. `writes` tells whether one writes in the
/// page, and `repeats` whether the key is held.
///
/// Whoever answers must not be in use.
pub fn run_unused(key: &Keystroke, repeats: bool, writes: bool, window: &mut Window, cx: &mut App) {
    let press = pressed(key, window.modifiers()).filter(|_| !window.has_active_prompt());
    let store = ShortcutStore::of(cx);
    let Some(press) = press.filter(|_| !store.is_recording()) else {
        return;
    };
    let press = Press { repeats, ..press };
    let now = Situation {
        platform: platform(cx),
        focus: Focus::Browser,
        has_command_center: false,
    };
    let (shortcuts, time, all) = (store.shortcuts(), time(cx), answering(window, cx));
    let can_run = |action| all.iter().any(|own| own.can_run(action, window, cx));
    let found = shortcuts
        .read(cx)
        .find_from_page(&press, writes, &now, time, can_run);
    shortcuts.update(cx, |shortcuts, _| shortcuts.start_over());
    if !found.runs.iter().any(|run| do_it(run, window, cx)) {
        shortcuts.update(cx, |shortcuts, _| shortcuts.wait_for(found));
    }
}

fn do_it(run: &Run, window: &mut Window, cx: &mut App) -> bool {
    let all = answering(window, cx);
    let is_done = all
        .iter()
        .any(|own| own.run(run.action, run.digit, window, cx));
    if is_done {
        all.iter().for_each(|own| own.pressed(run.action, cx));
    }
    is_done
}

/// For [`Answers::hear_first`]: does it if the key of now is not held already.
///
/// GPUI tells only those in the window whether it is, and right after this.
pub fn unless_held(
    window: &Window,
    cx: &mut App,
    does: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    cx.global::<WindowKeys>().due.replace(Some(Box::new(does)));
    window.defer(cx, |window, cx| {
        let due = cx.global::<WindowKeys>().due.take();
        if let Some(does) = due {
            does(window, cx);
        }
    });
}

/// The root of the window has to call this for each key that it hears, before anything in it.
pub(crate) fn hear_key(event: &KeyDownEvent, _: &mut Window, cx: &mut App) {
    if event.is_held {
        cx.global::<WindowKeys>().due.take();
    }
}

/// The root of the window has to call this when other modifiers are held.
pub(crate) fn hold(now: Modifiers, window: &mut Window, cx: &mut App) {
    Numbers::of(cx).update(cx, |numbers, cx| numbers.hold(now, cx));
    for own in answering(window, cx) {
        own.hold(now, window, cx);
    }
}

/// The root of the window has to call this when the user goes to another one.
pub(crate) fn lose_keys(cx: &mut App) {
    Numbers::of(cx).update(cx, numbers::Numbers::forget);
}
