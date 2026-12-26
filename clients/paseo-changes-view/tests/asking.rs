//! Answers what is asked before a branch is switched or changes are lost.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Task, px, size};
use paseo_changes_view::asking::{Failure, NotSwitched, Switches, discard_changes, switch_branch};
use paseo_ui::driver::Driver;
use paseo_ui::question::{NO, QUESTION, YES};
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::toast::TOAST;

#[derive(Clone, Copy)]
struct Stash(usize);

/// A folder with a Git that does what it is told, and writes that down.
#[derive(Default)]
struct Folder {
    done: RefCell<Vec<String>>,
    is_dirty: RefCell<bool>,
    stash: Option<Stash>,
    fails: Option<&'static str>,
}

impl Folder {
    fn does(&self, what: String) -> Result<(), Failure> {
        let fails = self.fails.is_some_and(|start| what.starts_with(start));
        self.done.borrow_mut().push(what);
        if fails {
            Err("It broke".into())
        } else {
            Ok(())
        }
    }
}

impl Switches for Folder {
    type Stash = Stash;

    fn switch(&self, branch: &str, _: &mut App) -> Task<Result<(), NotSwitched>> {
        let done = self.does(format!("switch {branch}"));
        Task::ready(if *self.is_dirty.borrow() {
            Err(NotSwitched::Uncommitted("Uncommitted".into()))
        } else {
            done.map_err(NotSwitched::Failed)
        })
    }

    fn put_aside(&self, branch: Option<&str>, _: &mut App) -> Task<Result<(), Failure>> {
        self.is_dirty.replace(false);
        Task::ready(self.does(format!("put aside {}", branch.unwrap_or("nothing"))))
    }

    fn stash_of(&self, branch: &str, _: &mut App) -> Task<Result<Option<Stash>, Failure>> {
        Task::ready(self.does(format!("look at {branch}")).map(|()| self.stash))
    }

    fn bring_back(&self, stash: Stash, _: &mut App) -> Task<Result<(), Failure>> {
        Task::ready(self.does(format!("bring back {}", stash.0)))
    }
}

struct Person {
    driver: Driver,
    folder: Rc<Folder>,
}

impl Person {
    fn switches(folder: Folder) -> Self {
        let mut person = Self {
            driver: open(),
            folder: Rc::new(folder),
        };
        let folder = person.folder.clone();
        person.driver.update(|window, cx| {
            switch_branch(folder, Some("main".into()), "other".into(), window, cx);
        });
        person.driver.wait(Duration::ZERO);
        person
    }

    /// What is asked, and what the buttons say.
    fn asked(&mut self) -> Option<[String; 3]> {
        let mut label = |name| self.driver.heard(name)?.label;
        Some([label(&QUESTION)?, label(&YES)?, label(&NO)?])
    }

    fn answers(&mut self, is_yes: bool) {
        let button = if is_yes { YES } else { NO };
        self.driver.click(&button);
        self.driver.wait(Duration::ZERO);
    }

    fn told(&mut self) -> Option<String> {
        self.driver.heard(&TOAST)?.label
    }

    fn done(&self) -> Vec<String> {
        self.folder.done.borrow().clone()
    }
}

fn open() -> Driver {
    Driver::open(size(px(1000.), px(700.)), Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.start(cx);
        shell
    })
}

#[test]
fn a_clean_folder_is_switched_at_once() {
    let mut person = Person::switches(Folder::default());
    assert_eq!(person.asked(), None);
    assert_eq!(person.done(), ["switch other", "look at other"]);
    assert_eq!(person.told(), None);
}

#[test]
fn changes_in_the_way_are_put_aside_after_a_yes() {
    let dirty = || Folder {
        is_dirty: RefCell::new(true),
        ..Folder::default()
    };
    let asked = ["Uncommitted changes", "Stash & Switch", "Cancel"].map(str::to_owned);
    let mut person = Person::switches(dirty());
    assert_eq!(person.asked(), Some(asked));
    person.answers(false);
    assert_eq!(person.done(), ["switch other"]);

    let mut person = Person::switches(dirty());
    person.answers(true);
    assert_eq!(person.asked(), None);
    let done = ["switch other", "put aside main", "switch other"];
    assert_eq!(person.done(), done);

    let mut person = Person::switches(Folder {
        fails: Some("put"),
        ..dirty()
    });
    person.answers(true);
    assert_eq!(person.done(), done[..2]);
    assert_eq!(person.told().as_deref(), Some("It broke"));
}

#[test]
fn what_was_put_aside_can_come_back() {
    let stashed = || Folder {
        stash: Some(Stash(2)),
        ..Folder::default()
    };
    let asked = ["Restore stashed changes?", "Restore", "Later"].map(str::to_owned);
    let mut person = Person::switches(stashed());
    assert_eq!(person.asked(), Some(asked));
    person.answers(false);
    assert_eq!(person.done().len(), 2);
    assert_eq!(person.told(), None);

    let mut person = Person::switches(stashed());
    person.answers(true);
    assert_eq!(person.done()[2..], ["bring back 2"]);
    assert_eq!(person.told().as_deref(), Some("Stashed changes restored"));

    let mut person = Person::switches(Folder {
        fails: Some("bring"),
        ..stashed()
    });
    person.answers(true);
    assert_eq!(person.told().as_deref(), Some("It broke"));
}

#[test]
fn a_failed_switch_is_told_but_not_a_failed_look() {
    let failing = |fails| Folder {
        fails: Some(fails),
        ..Folder::default()
    };
    assert_eq!(
        Person::switches(failing("switch")).told().as_deref(),
        Some("It broke")
    );
    assert_eq!(Person::switches(failing("look")).told(), None);
}

#[test]
fn changes_are_only_lost_after_a_yes() {
    let mut person = Person {
        driver: open(),
        folder: Rc::default(),
    };
    for (is_yes, expected) in [(false, 0), (true, 1)] {
        let folder = person.folder.clone();
        person.driver.update(|window, cx| {
            let discard = async move |_: &mut _| {
                folder.done.borrow_mut().push("discard".into());
                Err("It broke".into())
            };
            discard_changes("src/a.rs", discard, window, cx);
        });
        person.driver.wait(Duration::ZERO);
        let asked = ["Discard changes?", "Discard", "Cancel"].map(str::to_owned);
        assert_eq!(person.asked(), Some(asked));
        person.answers(is_yes);
        assert_eq!(person.done().len(), expected);
    }
    assert_eq!(person.told().as_deref(), Some("It broke"));
}
