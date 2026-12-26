//! With a made-up center. Nothing here asks macOS for anything or shows a notice.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::msg_send;
use objc2::rc::Retained;
use objc2_foundation::NSString;
use paseo_notifications::{Board, Destination, Notice, Place, Sent};

use super::center::{Names, request};
use super::*;

type Answered = Box<dyn Fn(bool) + Send + Sync>;
type Failed = Box<dyn Fn(String) + Send + Sync>;

#[derive(Clone, Default)]
struct FakeCenter {
    asked: Rc<RefCell<Vec<Answered>>>,
    shown: Rc<RefCell<Vec<(NoticeId, Shown, Failed)>>>,
}

impl Center for FakeCenter {
    fn ask(&self, answered: Answered) {
        self.asked.borrow_mut().push(answered);
    }

    fn show(&self, id: NoticeId, notice: &Shown, failed: Failed) {
        let one = (id, notice.clone(), failed);
        self.shown.borrow_mut().push(one);
    }
}

struct Trial {
    center: FakeCenter,
    numbers: Rc<RefCell<Vec<Option<NonZeroUsize>>>>,
    events: Arc<Mutex<Vec<Event>>>,
    board: Board<Mac>,
}

impl Trial {
    fn new(has_center: bool) -> Self {
        let center = FakeCenter::default();
        let numbers = Rc::new(RefCell::new(Vec::new()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let mac = Mac::with(
            has_center.then(|| Box::new(center.clone()) as _),
            {
                let numbers = numbers.clone();
                move |number| numbers.borrow_mut().push(number)
            },
            || true,
            {
                let events = events.clone();
                Arc::new(move |event| events.lock().unwrap().push(event))
            },
        );
        let place = Place::Desktop { plays_sound: false };
        Self {
            board: Board::new(mac, place),
            center,
            numbers,
            events,
        }
    }

    /// As the app does it with each event.
    fn hear(&mut self) -> Vec<Event> {
        let events = std::mem::take(&mut *self.events.lock().unwrap());
        for event in &events {
            if let Event::Answered(is_granted) = event {
                self.board.answered(*is_granted);
            }
        }
        events
    }

    fn titles(&self) -> Vec<String> {
        let shown = self.center.shown.borrow();
        shown.iter().map(|(_, one, _)| one.title.clone()).collect()
    }
}

fn notice(title: &str) -> Notice {
    Notice {
        title: title.into(),
        body: "Done.".into(),
        opens: None::<Destination>,
    }
}

#[test]
fn a_notice_waits_for_the_answer() {
    let mut trial = Trial::new(true);
    assert_eq!(trial.board.tell(notice("One")), Sent::Waits);
    assert!(trial.titles().is_empty());
    assert_eq!(trial.center.asked.borrow().len(), 1);
    (trial.center.asked.borrow()[0])(true);
    assert_eq!(trial.hear(), [Event::Answered(true)]);
    assert_eq!(trial.board.tell(notice("Two")), Sent::Shown);
    assert_eq!(trial.titles(), ["One", "Two"]);
    assert!(trial.center.shown.borrow()[0].1.is_silent);
}

#[test]
fn nothing_is_shown_after_a_no() {
    let mut trial = Trial::new(true);
    (trial.center.asked.borrow()[0])(false);
    trial.hear();
    assert_eq!(trial.board.system().permission(), Permission::Denied);
    assert_eq!(trial.board.tell(notice("One")), Sent::NotShown);
    assert!(trial.titles().is_empty());
}

#[test]
fn a_program_without_an_app_folder_shows_nothing() {
    let mut trial = Trial::new(false);
    assert_eq!(trial.board.tell(notice("One")), Sent::NotShown);
    assert_eq!(trial.board.system().permission(), Permission::Unsupported);
    assert!(trial.center.asked.borrow().is_empty());
}

#[test]
fn a_failure_is_told() {
    let mut trial = Trial::new(true);
    (trial.center.asked.borrow()[0])(true);
    trial.hear();
    let _ = trial.board.tell(notice("One"));
    let (id, _, failed) = trial.center.shown.borrow_mut().remove(0);
    failed("no room".into());
    assert_eq!(trial.hear(), [Event::Failed(id, "no room".into())]);
}

#[test]
fn the_number_goes_to_the_dock_and_away_again() {
    let mut trial = Trial::new(true);
    let three = NonZeroUsize::new(3);
    for number in [three, three, None] {
        trial.board.count(number);
    }
    assert_eq!(*trial.numbers.borrow(), [three, None]);
}

#[test]
fn a_notice_of_an_earlier_start_is_not_mixed_up() {
    let (earlier, now) = (Names::of("1-7"), Names::of("2-7"));
    let id = NoticeId(3);
    assert_eq!(now.find(&now.name(id)), Some(id));
    assert_eq!(now.find(&earlier.name(id)), None);
    assert_eq!(now.find("2-7/x"), None);
}

#[test]
fn macos_gets_the_whole_notice() {
    let shown = |body: Option<&str>, is_silent| Shown {
        title: "Agent finished".into(),
        body: body.map(str::to_owned),
        is_silent,
    };
    let full = request("1-7/3", &shown(Some("All tests pass — 完了"), false));
    let content = full.content();
    assert_eq!(full.identifier().to_string(), "1-7/3");
    assert_eq!(content.title().to_string(), "Agent finished");
    assert_eq!(content.body().to_string(), "All tests pass — 完了");
    assert!(content.sound().is_some() && full.trigger().is_none());
    let short = request("1-7/4", &shown(None, true)).content();
    // SAFETY: The method has this type. The one of the crate can't tell that there is no text.
    let body: Option<Retained<NSString>> = unsafe { msg_send![&*short, body] };
    assert!(body.is_none() && short.sound().is_none());
}
