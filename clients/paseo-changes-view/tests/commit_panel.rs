//! Uses the tab of one commit as a person would, without a window and without a daemon.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Entity, Pixels, Size, point, px, size};
use paseo_changes::CommitDiff;
use paseo_changes_view::{CommitPanel, CommitSays, Preferences, Preferred, names};
use paseo_content::changes::Kind;
use paseo_content::diff::{Arrangement, Body, Change, File, Hunk, Line, Span};
use paseo_ui::content::Choices;
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, diff_header};
use paseo_ui::theme::Preference;

const WINDOW: Size<Pixels> = size(px(1000.), px(700.));

struct Person {
    driver: Driver,
    panel: Entity<CommitPanel>,
    heard: Rc<RefCell<Vec<Preferences>>>,
}

fn files() -> CommitSays {
    let line = |kind, text: &str| Line {
        kind,
        text: text.into(),
        pieces: vec![],
    };
    let one = Span { start: 1, count: 1 };
    CommitSays::Commit(CommitDiff::Files(vec![Arc::new(File {
        path: "feature.txt".into(),
        old_path: None,
        change: Change::Modified,
        additions: 1,
        deletions: 1,
        body: Body::Hunks(vec![Hunk {
            old: one,
            new: one,
            lines: vec![line(Kind::Removed, "before"), line(Kind::Added, "after")],
        }]),
    })]))
}

impl Person {
    fn new() -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(vec![]));
        let (out, events) = (made.clone(), heard.clone());
        let driver = Driver::open(WINDOW, Preference::Auto, move |window, cx| {
            let look = Choices {
                ui: "Sans".into(),
                mono: "Mono".into(),
                syntax: paseo_highlight::Theme::One,
            };
            let me = cx.entity();
            cx.subscribe(&me, move |_, _, Preferred(preferences), _| {
                events.borrow_mut().push(*preferences);
            })
            .detach();
            out.replace(Some(me));
            CommitPanel::new(look, window, cx)
        });
        let panel = made.take().expect("it was made");
        Self {
            driver,
            panel,
            heard,
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut CommitPanel, &mut Context<CommitPanel>)) {
        let panel = self.panel.clone();
        self.driver.update(|_, cx| panel.update(cx, change));
        self.driver.wait(Duration::from_millis(20));
    }

    fn reads() -> Self {
        let mut person = Self::new();
        person.change(|panel, cx| panel.tell(files(), cx));
        person
    }

    fn label(&mut self, name: &Name) -> Option<String> {
        let heard = self.driver.heard(name)?;
        heard.label.map(|label| label.to_string())
    }
}

#[test]
fn it_says_why_there_are_no_changes() {
    let mut person = Person::new();
    let commit = CommitSays::Commit;
    for (says, name, text) in [
        (
            commit(CommitDiff::Loading),
            names::COMMIT_LOADING,
            "Loading...",
        ),
        (
            CommitSays::NoFolder,
            names::COMMIT_NO_FOLDER,
            "Workspace directory not found.",
        ),
        (
            commit(CommitDiff::Unsupported),
            names::COMMIT_UNSUPPORTED,
            "Update the host to view commit diffs.",
        ),
        (
            commit(CommitDiff::Failed),
            names::COMMIT_FAILED,
            "Failed to load diff",
        ),
        (
            commit(CommitDiff::Files(vec![])),
            names::COMMIT_EMPTY,
            "No changes",
        ),
    ] {
        person.change(|panel, cx| panel.tell(says, cx));
        assert_eq!(person.label(&name).as_deref(), Some(text));
        assert!(person.driver.find(&names::COMMIT_BAR).is_some());
    }
    person.change(|panel, cx| panel.tell(files(), cx));
    assert!(person.driver.find(&names::COMMIT_EMPTY).is_none());
}

#[test]
fn it_has_the_files_with_what_they_count() {
    let mut person = Person::reads();
    let label = person.label(&diff_header(0));
    assert_eq!(label.as_deref(), Some("feature.txt, +1, -1"));
}

#[test]
fn the_other_arrangement_is_told_to_be_kept() {
    let mut person = Person::reads();
    let bar = person.driver.find(&names::COMMIT_BAR).expect("a bar");
    let button = person.driver.find(&names::COMMIT_LAYOUT).expect("a button");
    assert_eq!(bar.size.height, px(36.));
    assert_eq!(button.size, size(px(20.), px(20.)));
    for (before, arrangement) in [
        ("Switch to side-by-side diff", Arrangement::Split),
        ("Switch to unified diff", Arrangement::Unified),
    ] {
        let label = person.label(&names::COMMIT_LAYOUT);
        assert_eq!(label.as_deref(), Some(before));
        person.driver.click(&names::COMMIT_LAYOUT);
        let preferred = Preferences {
            arrangement,
            ..Preferences::default()
        };
        assert_eq!(person.heard.take(), [preferred]);
    }
}

#[test]
fn a_narrow_window_has_no_second_side_and_no_bar() {
    let mut person = Person::reads();
    person.change(|panel, cx| {
        let preferences = Preferences {
            arrangement: Arrangement::Split,
            ..Preferences::default()
        };
        panel.set_preferences(preferences, cx);
    });
    person.driver.resize(size(px(480.), px(900.)));
    assert!(person.driver.find(&names::COMMIT_BAR).is_none());
    assert!(person.driver.find(&diff_header(0)).is_some());
    person.driver.resize(WINDOW);
    let label = person.label(&names::COMMIT_LAYOUT);
    assert_eq!(label.as_deref(), Some("Switch to unified diff"));
}

#[test]
fn its_text_is_copied_from_the_menu() {
    let mut person = Person::reads();
    let header = person.driver.find(&diff_header(0)).expect("a header");
    let position = header.bottom_left() + point(px(100.), px(27.));
    person.driver.update(|window, cx| {
        use gpui::InputEvent;
        let event = gpui::MouseDownEvent {
            button: gpui::MouseButton::Right,
            position,
            click_count: 1,
            ..gpui::MouseDownEvent::default()
        };
        window.dispatch_event(event.to_platform_input(), cx);
    });
    person.driver.wait(Duration::from_millis(400));
    person.driver.click(&names::COPY_LINE);
    let copied = person.driver.update(|_, cx| cx.read_from_clipboard());
    let copied = copied.and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("after"));
}
