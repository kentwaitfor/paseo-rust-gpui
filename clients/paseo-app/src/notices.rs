//! Shows notices through the system, for all windows together.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Entity};
#[cfg(target_os = "macos")]
use objc2::MainThreadMarker;
use paseo_notifications::{Board, Place, System};
use paseo_settings_view::{Choices, Notices};
use paseo_system_notifications::Event;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::{Kept, Windows, front};

/// Whether the last click brought a window to the front. The system asks for it while it can't
/// reach the windows, so the app does it before.
type InFront = Rc<Cell<bool>>;

/// `None` if this system has no notices for the app. On macOS, this asks the person for the
/// permission, once and only in a real app.
pub(crate) fn start(kept: &Kept, cx: &mut App) -> Option<Entity<Notices>> {
    let (tell, events) = unbounded_channel();
    let in_front = InFront::default();
    let brought = in_front.clone();
    let system = system(move || brought.get(), move |event| drop(tell.send(event)))?;
    Some(follow(
        system,
        events,
        in_front,
        (&kept.choices, kept.windows.clone()),
        cx,
    ))
}

#[cfg(target_os = "macos")]
fn system(
    bring_to_front: impl FnMut() -> bool + 'static,
    tell: impl Fn(Event) + Send + Sync + 'static,
) -> Option<Box<dyn System>> {
    let mac = paseo_system_notifications::Mac::new(MainThreadMarker::new()?, bring_to_front, tell);
    Some(Box::new(mac))
}

#[cfg(target_os = "linux")]
fn system(
    bring_to_front: impl FnMut() -> bool + 'static,
    tell: impl Fn(Event) + Send + Sync + 'static,
) -> Option<Box<dyn System>> {
    let app = paseo_system_notifications::App {
        name: "Paseo".into(),
        desktop_entry: None,
        picture: None,
    };
    let linux = paseo_system_notifications::Linux::new(app, bring_to_front, tell);
    Some(Box::new(linux))
}

fn follow(
    system: Box<dyn System>,
    mut events: UnboundedReceiver<Event>,
    in_front: InFront,
    (choices, windows): (&Entity<Choices>, Windows),
    cx: &mut App,
) -> Entity<Notices> {
    let plays_sound = choices.read(cx).desktop().plays_sound();
    let notices = cx.new(|_| Board::new(system, Place::Desktop { plays_sound }));
    let hears = notices.downgrade();
    cx.spawn(async move |cx| {
        while let Some(event) = events.recv().await {
            let Some(notices) = hears.upgrade() else {
                return;
            };
            cx.update(|cx| hear(event, &notices, &in_front, &windows, cx));
        }
    })
    .detach();
    notices
}

fn hear(
    event: Event,
    notices: &Entity<Notices>,
    in_front: &InFront,
    windows: &Windows,
    cx: &mut App,
) {
    match event {
        Event::Answered(is_granted) => notices.update(cx, |notices, cx| {
            notices.answered(is_granted);
            cx.notify();
        }),
        Event::Clicked(id) => {
            let window = front::bring(None, cx);
            in_front.set(window.is_some());
            let opens = notices.update(cx, |notices, _| notices.clicked(id));
            if let (Some(window), Some(opens)) = (window, opens) {
                windows.open(window, opens, cx);
            }
        }
        Event::Closed(id) => notices.update(cx, |notices, _| notices.closed(id)),
        Event::Failed(_, why) => crate::say(&format!("A notice was not shown: {why}")),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::num::NonZeroUsize;

    use gpui::TestAppContext;
    use paseo_notifications::{Notice, NoticeId, Permission, Sent, Shown};
    use tokio::sync::mpsc::UnboundedSender;

    use super::*;
    use crate::tests::{open, start as before};

    #[derive(Default)]
    pub(crate) struct Seen {
        pub(crate) is_granted: bool,
        pub(crate) shown: Vec<(NoticeId, Shown)>,
        clicks: Vec<bool>,
        pub(crate) numbers: Vec<Option<NonZeroUsize>>,
    }

    /// Asks nobody and shows nothing.
    struct Desk {
        seen: Rc<RefCell<Seen>>,
        in_front: InFront,
    }

    impl System for Desk {
        fn permission(&self) -> Permission {
            if self.seen.borrow().is_granted {
                Permission::Granted
            } else {
                Permission::Open
            }
        }

        fn ask(&mut self) {}

        fn show(&mut self, id: NoticeId, notice: Shown) {
            self.seen.borrow_mut().shown.push((id, notice));
        }

        fn bring_to_front(&mut self) -> bool {
            self.seen.borrow_mut().clicks.push(self.in_front.get());
            self.in_front.get()
        }

        fn count(&mut self, number: Option<NonZeroUsize>) {
            self.seen.borrow_mut().numbers.push(number);
        }
    }

    /// Gives the notices to the app.
    pub(crate) fn desk(
        kept: &mut Kept,
        app: &mut TestAppContext,
    ) -> (Entity<Notices>, UnboundedSender<Event>, Rc<RefCell<Seen>>) {
        let (tell, events) = unbounded_channel();
        let (seen, in_front) = (Rc::<RefCell<Seen>>::default(), InFront::default());
        let desk = Box::new(Desk {
            seen: seen.clone(),
            in_front: in_front.clone(),
        });
        let notices = app.update(|cx| {
            follow(
                desk,
                events,
                in_front,
                (&kept.choices, kept.windows.clone()),
                cx,
            )
        });
        kept.notices = Some(notices.clone());
        (notices, tell, seen)
    }

    #[test]
    fn a_notice_waits_for_the_answer_and_a_click_brings_a_window() {
        let mut app = TestAppContext::single();
        let mut kept = before(&mut app);
        app.update(|cx| {
            kept.choices.update(cx, |choices, cx| {
                choices.change_desktop(|own| own.play_sound(false), cx)
            });
        });
        let (notices, tell, seen) = desk(&mut kept, &mut app);
        let sent = app.update(|cx| notices.update(cx, |all, _| all.tell(Notice::for_trying())));
        assert_eq!(sent, Sent::Waits);
        assert!(seen.borrow().shown.is_empty());

        seen.borrow_mut().is_granted = true;
        tell.send(Event::Answered(true)).unwrap();
        app.run_until_parked();
        let (id, notice) = seen.borrow().shown[0].clone();
        assert!(notice.is_silent);

        tell.send(Event::Clicked(id)).unwrap();
        app.run_until_parked();
        assert_eq!(seen.borrow().clicks, [false], "there is no window");
        let (window, _) = open(&kept, &mut app);
        app.update_window(window, |_, window, _| window.refresh())
            .expect("it is open");
        tell.send(Event::Clicked(id)).unwrap();
        app.run_until_parked();
        assert_eq!(seen.borrow().clicks, [false, true]);
        assert_eq!(app.update(|cx| cx.active_window()), Some(window));
    }

    /// Tests and a program that was only built never ask the person.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_without_an_app_folder_has_no_permission_to_ask_for() {
        let main = MainThreadMarker::new();
        // Tests run beside the main thread, where the real one can't even be made.
        assert!(main.is_none() && system(|| true, |_| {}).is_none());
    }
}
