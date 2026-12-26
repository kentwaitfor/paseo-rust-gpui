//! The question before something is lost, and the dialog that gives something another name.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Entity, Pixels, Size, Task, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::overlay;
use paseo_ui::question::{self, NO, QUESTION, Question, TICK, YES};
use paseo_ui::rename::Rename;
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;

const WINDOW: Size<Pixels> = size(px(1200.), px(800.));
const RENAME: Name = Name::new("rename");
const INPUT: Name = Name::new("rename-input");
const ERROR: Name = Name::new("rename-error");
const CANCEL: Name = Name::new("rename-cancel");
const SUBMIT: Name = Name::new("rename-submit");

fn open() -> (Driver, Entity<Shell>) {
    let mut shell = None;
    let driver = Driver::open(WINDOW, Preference::Auto, |window, cx| {
        shell = Some(cx.entity());
        let mut shell = Shell::new(window, cx);
        shell.start(cx);
        shell
    });
    (driver, shell.unwrap())
}

type Way = fn(&mut Driver);

/// Tells what the answer is, once there is one.
fn asked(driver: &mut Driver) -> Rc<Cell<Option<bool>>> {
    let answer = Rc::new(Cell::new(None));
    let told = answer.clone();
    driver.update(move |window, cx| {
        let question = Question::new("Close terminal?", "It ends what runs in it.", "Close");
        let asked = question::ask(question, window, cx);
        cx.spawn(async move |_| told.set(Some(asked.await)))
            .detach();
    });
    driver.wait(Duration::ZERO);
    answer
}

/// The same for one with a box to tick.
fn asked_with_tick(driver: &mut Driver) -> Rc<Cell<Option<(bool, bool)>>> {
    let answer = Rc::new(Cell::new(None));
    let told = answer.clone();
    driver.update(move |window, cx| {
        let question = Question::new("Open it?", "It is an address.", "Here").no("There");
        let asked = question::ask_with_tick(question, "Don't ask again", window, cx);
        cx.spawn(async move |_| told.set(Some(asked.await)))
            .detach();
    });
    driver.wait(Duration::ZERO);
    answer
}

#[test]
fn a_question_can_have_a_box_to_tick() {
    let (mut driver, _) = open();
    let ways: [(Way, (bool, bool)); 5] = [
        (|driver| driver.click(&YES), (true, false)),
        (|driver| driver.click(&TICK), (true, true)),
        (|driver| driver.press("tab space"), (true, true)),
        (|driver| driver.press("tab space space"), (true, false)),
        (|driver| driver.press("escape"), (false, false)),
    ];
    for (at, (way, expected)) in ways.into_iter().enumerate() {
        let answer = asked_with_tick(&mut driver);
        way(&mut driver);
        driver.wait(Duration::ZERO);
        if answer.get().is_none() {
            driver.click(&YES);
            driver.wait(Duration::ZERO);
        }
        assert_eq!(answer.get(), Some(expected), "{at}");
    }
    // The next question has none.
    let answer = asked(&mut driver);
    assert!(driver.find(&QUESTION).is_some() && driver.find(&TICK).is_none());
    driver.click(&YES);
    driver.wait(Duration::ZERO);
    assert_eq!(answer.get(), Some(true));
}

#[test]
fn a_question_waits_for_its_answer() {
    let (mut driver, _) = open();
    let ways: [(Way, bool); 6] = [
        (|driver| driver.click(&YES), true),
        (|driver| driver.click(&NO), false),
        (|driver| driver.press("enter"), true),
        (|driver| driver.press("escape"), false),
        // The button with the keyboard hears Return by itself.
        (|driver| driver.press("tab enter"), false),
        (|driver| driver.press("tab tab enter"), true),
    ];
    for (at, (way, expected)) in ways.into_iter().enumerate() {
        let answer = asked(&mut driver);
        assert!(driver.find(&QUESTION).is_some(), "{at}");
        assert!(driver.update(|_, cx| overlay::is_open(cx)), "{at}");
        assert_eq!(answer.get(), None, "{at}");
        way(&mut driver);
        driver.wait(Duration::ZERO);
        assert_eq!(answer.get(), Some(expected), "{at}");
        assert!(driver.find(&QUESTION).is_none(), "{at}");
        assert!(!driver.update(|_, cx| overlay::is_open(cx)), "{at}");
    }
}

struct Renaming {
    driver: Driver,
    /// What was to be saved.
    saved: Rc<RefCell<Vec<String>>>,
    result: Rc<RefCell<Result<(), String>>>,
}

impl Renaming {
    /// Of something that is called "Old", with at most eight letters.
    fn open() -> Self {
        let (mut driver, shell) = open();
        let saved = Rc::new(RefCell::new(vec![]));
        let result = Rc::new(RefCell::new(Ok(())));
        let (names, answer) = (saved.clone(), result.clone());
        driver.update(move |window, cx| {
            let save = Box::new(move |name, cx: &mut gpui::App| {
                names.borrow_mut().push(name);
                let answer = answer.borrow().clone();
                let wait = cx.background_executor().timer(Duration::from_millis(100));
                cx.spawn(async move |_| {
                    wait.await;
                    answer
                }) as Task<_>
            });
            let rename =
                cx.new(|cx| Rename::new(RENAME, "Rename it", "Old".into(), 8, save, window, cx));
            shell.update(cx, |shell, cx| {
                shell.open_sheet(RENAME, rename, window, cx);
            });
        });
        driver.wait(Duration::from_millis(50));
        driver.wait(Duration::ZERO);
        Self {
            driver,
            saved,
            result,
        }
    }

    fn settle(&mut self) {
        self.driver.wait(Duration::from_millis(100));
        for _ in 0..20 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn is_open(&mut self) -> bool {
        self.driver.find(&RENAME).is_some()
    }
}

#[test]
fn a_new_name_is_saved_before_the_dialog_goes() {
    let mut renaming = Renaming::open();
    // The old one is selected, and only so many letters have room.
    renaming.driver.type_text("Something new");
    renaming.driver.press("enter");
    assert_eq!(*renaming.saved.borrow(), ["Somethin"]);
    // It waits, and nothing closes it.
    renaming.driver.press("escape");
    renaming.driver.click(&CANCEL);
    renaming.driver.wait(Duration::from_millis(50));
    assert!(renaming.is_open());
    renaming.settle();
    assert!(!renaming.is_open());
    assert_eq!(renaming.saved.borrow().len(), 1);
}

#[test]
fn the_old_name_and_none_are_not_saved() {
    let mut renaming = Renaming::open();
    renaming.driver.click(&SUBMIT);
    renaming.driver.press("enter");
    assert!(renaming.driver.find(&ERROR).is_none());
    renaming.driver.click(&INPUT);
    renaming.driver.press("secondary-a backspace");
    renaming.driver.click(&SUBMIT);
    assert!(renaming.driver.find(&ERROR).is_none());
    renaming.driver.click(&INPUT);
    renaming.driver.press("enter");
    assert!(renaming.driver.find(&ERROR).is_some());
    assert!(renaming.saved.borrow().is_empty());
    // Return ended the typing.
    renaming.driver.type_text("New");
    assert!(renaming.driver.find(&ERROR).is_some());
    renaming.driver.click(&INPUT);
    renaming.driver.type_text("New");
    assert!(renaming.driver.find(&ERROR).is_none());
    renaming.driver.press("enter escape");
    assert_eq!(*renaming.saved.borrow(), ["New"]);
}

#[test]
fn a_name_that_was_not_saved_can_be_tried_again() {
    let mut renaming = Renaming::open();
    *renaming.result.borrow_mut() = Err(String::new());
    renaming.driver.type_text("New");
    renaming.driver.press("enter");
    renaming.settle();
    assert!(renaming.driver.find(&ERROR).is_some());
    *renaming.result.borrow_mut() = Ok(());
    renaming.driver.click(&SUBMIT);
    renaming.settle();
    assert!(!renaming.is_open());
    assert_eq!(*renaming.saved.borrow(), ["New", "New"]);
}

#[test]
fn escape_closes_it_after_return() {
    let mut renaming = Renaming::open();
    renaming.driver.press("backspace enter escape");
    renaming.settle();
    assert!(!renaming.is_open());
}
