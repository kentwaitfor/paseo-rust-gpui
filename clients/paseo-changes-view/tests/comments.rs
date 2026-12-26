//! Writes comments on changes as a person would, and sends them to an agent.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext, Context, Entity, Pixels, Point, Size, px, size};
use paseo_changes::{Checkout, Diff, Git};
use paseo_changes_view::{
    Feedback, Panel, PanelEvent, Place, Preferences, Recipient, Reviews, Shows, Status, Told, names,
};
use paseo_content::changes::Kind::{Added, Removed};
use paseo_content::diff::{Arrangement, Body, Change, File, Hunk, Line, Span};
use paseo_ui::content::Choices;
use paseo_ui::driver::Driver;
use paseo_ui::file_menu::Offers;
use paseo_ui::icon::Icon;
use paseo_ui::names::{DIFF_COMMENT, Name, diff_header};
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{Screen, Shell};
use paseo_ui::storage::{Memory, Storage};
use paseo_ui::theme::Preference;
use paseo_ui::toast::TOAST;

const WINDOW: Size<Pixels> = size(px(1000.), px(700.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));

struct Person {
    driver: Driver,
    panel: Entity<Panel>,
    reviews: Option<Entity<Reviews>>,
    storage: Rc<Memory>,
    heard: Rc<RefCell<Vec<PanelEvent>>>,
}

fn file(path: &str) -> Arc<File> {
    let line = |kind, text: &str| Line {
        kind,
        text: text.into(),
        pieces: vec![],
    };
    let one = Span { start: 7, count: 1 };
    Arc::new(File {
        path: path.into(),
        old_path: None,
        change: Change::Modified,
        additions: 1,
        deletions: 1,
        body: Body::Hunks(vec![Hunk {
            old: one,
            new: one,
            lines: vec![line(Removed, "before"), line(Added, "after")],
        }]),
    })
}

fn told(files: Vec<Arc<File>>, agents: &[&str]) -> Told {
    let agent = |name: &&str| Recipient {
        agent: format!("agent-{name}"),
        label: (*name).to_owned().into(),
        icon: Icon::Bot,
    };
    Told {
        status: Status::Known(Checkout {
            git: Some(Git {
                branch: Some("feature".into()),
                base: Some("main".into()),
                is_dirty: true,
                ..Git::default()
            }),
            error: None,
        }),
        diff: Diff::Files {
            files,
            is_too_large: false,
        },
        refreshes: Some(false),
        agents: agents.iter().map(agent).collect(),
        ..Told::default()
    }
}

impl Person {
    fn without_reviews(window: Size<Pixels>) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(vec![]));
        let (out, events) = (made.clone(), heard.clone());
        let driver = Driver::open(window, Preference::Auto, move |window, cx| {
            let look = Choices {
                ui: "Sans".into(),
                mono: "Mono".into(),
                syntax: paseo_highlight::Theme::One,
            };
            let panel =
                cx.new(|cx| Panel::new(Shows::Changes, look, Offers::default(), window, cx));
            let hear = move |_: &mut Shell, _, event: &PanelEvent, _: &mut Context<Shell>| {
                events.borrow_mut().push(event.clone());
            };
            cx.subscribe(&panel, hear).detach();
            out.replace(Some(panel.clone()));
            let screen = Screen {
                header: None,
                body: panel.into(),
                actions: None,
            };
            // This is where the short messages are.
            let mut shell = Shell::new(window, cx);
            shell.start(cx);
            shell.show(screen, cx);
            shell
        });
        let mut person = Self {
            driver,
            panel: made.take().expect("it was made"),
            reviews: None,
            storage: Rc::default(),
            heard,
        };
        person.told(&["one"]);
        person
    }

    fn reads(window: Size<Pixels>) -> Self {
        let mut person = Self::without_reviews(window);
        person.review();
        person
    }

    /// Starts to keep comments, with those that are in the storage.
    fn review(&mut self) {
        let (panel, storage) = (self.panel.clone(), self.storage.clone());
        let reviews = self.driver.update(|_, cx| {
            let reviews = cx.new(|_| Reviews::new(storage));
            let place = Place {
                host: "here".into(),
                workspace: Some("w".into()),
                folder: "/repo".into(),
            };
            panel.update(cx, |panel, cx| panel.review(reviews.clone(), place, cx));
            reviews
        });
        self.reviews = Some(reviews);
        self.settle();
    }

    fn told(&mut self, agents: &[&str]) {
        self.tell(told(vec![file("a.rs"), file("b.rs")], agents));
    }

    fn tell(&mut self, told: Told) {
        let panel = self.panel.clone();
        self.driver
            .update(|_, cx| panel.update(cx, |panel, cx| panel.tell(told, cx)));
        self.settle();
    }

    fn settle(&mut self) {
        self.driver.wait(Duration::from_millis(400));
    }

    fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn label(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }

    /// The added line of the first file.
    fn line(&mut self) -> Point<Pixels> {
        let header = self.driver.find(&diff_header(0)).expect("a header");
        header.bottom_left() + gpui::point(px(100.), px(18. * 1.5))
    }

    fn start(&mut self) {
        let line = self.line();
        self.driver.move_mouse(line);
        self.driver.click(&DIFF_COMMENT);
        self.settle();
    }

    fn comment(&mut self, text: &str) {
        self.start();
        self.driver.type_text(text);
        self.driver.press("ctrl-enter");
        self.settle();
    }

    /// What is kept of the comments, from one end of `field` to the other.
    fn kept(&self, field: &str) -> Vec<String> {
        let text = self.storage.read(paseo_review::NAME).unwrap_or_default();
        let start = format!("\"{field}\":\"");
        let parts = text.split(&start).skip(1);
        parts
            .filter_map(|part| Some(part.split_once('"')?.0.to_owned()))
            .collect()
    }

    /// A button on the first comment.
    fn button(&self, does: &str) -> Name {
        Name::of(&format!("review-comment-{does}"), &self.kept("id")[0])
    }

    fn sent(&self) -> Vec<Feedback> {
        let heard = self.heard.take().into_iter();
        let sent = heard.filter_map(|event| match event {
            PanelEvent::Feedback(feedback) => Some(feedback),
            _ => None,
        });
        sent.collect()
    }

    /// How many comments go with the next message, each time that this changed.
    fn attached(&self) -> Vec<usize> {
        let heard = self.heard.take().into_iter();
        let attached = heard.filter_map(|event| match event {
            PanelEvent::Attached(attached) => {
                Some(attached.map_or(0, |attached| attached.attachment.comments.len()))
            }
            _ => None,
        });
        attached.collect()
    }

    fn was_sent(&mut self, feedback: Feedback, result: Result<(), Option<String>>) {
        let reviews = self.reviews.clone().expect("comments are kept");
        self.driver.update(|_, cx| {
            reviews.update(cx, |reviews, cx| reviews.was_sent(feedback, result, cx));
        });
        self.settle();
    }
}

#[test]
fn a_comment_is_written_below_its_line_and_kept() {
    let mut person = Person::reads(WINDOW);
    let next = person.driver.find(&diff_header(1)).expect("a header");
    person.start();
    assert!(person.driver.has_focus(&names::EDITOR_INPUT));
    let editor = person.driver.find(&names::EDITOR).expect("an editor");
    assert!(editor.top() > person.line().y);
    let moved = person.driver.find(&diff_header(1)).expect("a header");
    assert_eq!(moved.top() - next.top(), px(132. + 16.));
    // Nothing is no comment.
    person.driver.press("ctrl-enter");
    person.driver.click(&names::EDITOR_SAVE);
    assert!(person.sees(&names::EDITOR));
    person.driver.type_text("One");
    person.driver.press("shift-enter");
    person.driver.type_text("two");
    person.driver.click(&names::EDITOR_SAVE);
    person.settle();
    assert!(!person.sees(&names::EDITOR));
    assert_eq!(person.kept("body"), ["One\\ntwo"]);
    let moved = person.driver.find(&diff_header(1)).expect("a header");
    assert_eq!(moved.top() - next.top(), px(72. + 16.));
    assert_eq!(person.attached(), [1]);
    // Another panel later shows it again.
    person.review();
    let edit = person.button("edit");
    assert!(person.sees(&edit));
}

#[test]
fn a_comment_that_is_given_up_leaves_nothing() {
    let mut person = Person::reads(WINDOW);
    for by_key in [true, false] {
        person.start();
        person.driver.type_text("One");
        if by_key {
            person.driver.press("escape");
        } else {
            person.driver.click(&names::EDITOR_CANCEL);
        }
        person.settle();
        assert!(!person.sees(&names::EDITOR));
    }
    assert_eq!(person.kept("body"), [""; 0]);
    assert!(!person.sees(&names::FEEDBACK));
}

#[test]
fn a_comment_is_changed_and_deleted() {
    let mut person = Person::reads(WINDOW);
    person.comment("One");
    let (edit, delete) = (person.button("edit"), person.button("delete"));
    person.driver.click(&edit);
    person.settle();
    assert!(!person.sees(&edit));
    // The field begins at the start of its text.
    person.driver.type_text("Not ");
    person.driver.press("ctrl-enter");
    person.settle();
    assert_eq!(person.kept("body"), ["Not One"]);
    person.driver.click(&delete);
    person.settle();
    assert_eq!(person.kept("body"), [""; 0]);
    assert!(!person.sees(&delete));
    assert_eq!(person.attached(), [1, 1, 0]);
}

#[test]
fn nobody_writes_where_comments_are_not_kept() {
    let mut person = Person::without_reviews(WINDOW);
    let line = person.line();
    person.driver.move_mouse(line);
    person.settle();
    assert!(!person.sees(&DIFF_COMMENT));
}

#[test]
fn only_lines_can_be_written_about() {
    let mut person = Person::reads(WINDOW);
    let line = person.line();
    person.driver.hover(&diff_header(0));
    person.settle();
    assert!(!person.sees(&DIFF_COMMENT));
    person.driver.move_mouse(line);
    assert!(person.sees(&DIFF_COMMENT));
}

#[test]
fn the_page_leaves_a_comment_alone() {
    let mut person = Person::reads(WINDOW);
    person.comment("One");
    let edit = person.button("edit");
    let beside = person.driver.find(&edit).expect("a button").center();
    person
        .driver
        .click_at(beside - gpui::point(px(60.), px(0.)));
    person.start();
    person.driver.type_text("Two");
    person.driver.press("secondary-a");
    person.driver.press("secondary-c");
    person.driver.press("right");
    person.driver.press("secondary-v");
    person.driver.right_click(&names::EDITOR_FRAME);
    person.settle();
    assert!(!person.sees(&names::TEXT_MENU));
    person.driver.click(&names::EDITOR_SAVE);
    person.settle();
    assert_eq!(person.kept("body"), ["One", "TwoTwo"]);
}

#[test]
fn an_agent_gets_the_comments() {
    let mut person = Person::reads(WINDOW);
    assert!(!person.sees(&names::FEEDBACK));
    person.comment("One");
    person.comment("Two");
    let label = person.label(&names::FEEDBACK);
    assert_eq!(label.as_deref(), Some("Send feedback (2)"));
    person.sent();
    person.driver.click(&names::FEEDBACK);
    let feedback = person.sent().pop().expect("it was sent");
    assert_eq!(feedback.to.agent, "agent-one");
    assert_eq!(feedback.attachment.comments.len(), 2);
    let label = person.label(&names::FEEDBACK);
    assert_eq!(label.as_deref(), Some("Sending feedback (2)"));
    // It goes only once.
    person.driver.click(&names::FEEDBACK);
    assert_eq!(person.sent(), []);
    // What is written meanwhile stays.
    person.comment("Three");
    person.was_sent(feedback, Ok(()));
    assert_eq!(person.kept("body"), ["Three"]);
    assert!(person.sees(&TOAST));
}

#[test]
fn comments_that_did_not_arrive_stay() {
    let mut person = Person::reads(WINDOW);
    person.comment("One");
    for (reason, said) in [
        (Some("No room"), "No room"),
        (None, "Failed to send feedback. Try again."),
    ] {
        person.sent();
        person.driver.click(&names::FEEDBACK);
        let feedback = person.sent().pop().expect("it was sent");
        person.was_sent(feedback, Err(reason.map(str::to_owned)));
        let notice = person.label(&names::FEEDBACK_NOTICE);
        assert_eq!(notice.as_deref(), Some(said));
    }
    assert_eq!(person.kept("body"), ["One"]);
}

#[test]
fn one_of_several_agents_is_chosen() {
    let mut person = Person::reads(WINDOW);
    person.comment("One");
    person.told(&["one", "two"]);
    person.sent();
    person.driver.click(&names::FEEDBACK);
    person.settle();
    assert_eq!(person.sent(), []);
    let two = Name::of(names::FEEDBACK_MENU.as_str(), "agent-two");
    person.driver.click(&two);
    person.settle();
    let agents: Vec<_> = person
        .sent()
        .into_iter()
        .map(|sent| sent.to.agent)
        .collect();
    assert_eq!(agents, ["agent-two"]);
}

#[test]
fn it_says_why_nothing_can_be_sent() {
    let mut person = Person::reads(WINDOW);
    person.comment("One");
    assert!(!person.sees(&names::FEEDBACK_NOTICE));
    let offline = Told {
        is_offline: true,
        ..told(vec![file("a.rs")], &["one"])
    };
    let cases = [
        (
            told(vec![file("a.rs")], &[]),
            "Open an agent tab in this workspace to send feedback.",
        ),
        (offline, "Connect to the host to send feedback."),
        (
            told(vec![file("b.rs")], &["one"]),
            "Saved comments no longer match this diff.",
        ),
    ];
    for (now, said) in cases {
        person.tell(now);
        let notice = person.label(&names::FEEDBACK_NOTICE);
        assert_eq!(notice.as_deref(), Some(said));
        person.sent();
        person.driver.click(&names::FEEDBACK);
        assert_eq!(person.sent(), []);
    }
}

#[test]
fn a_phone_writes_in_a_sheet() {
    let mut person = Person::reads(PHONE);
    person.driver.update(|_, cx| cx.set_global(Pointer::Finger));
    let line = person.line();
    let start = |person: &mut Person| {
        person.driver.touch(line, &[], Duration::ZERO);
        person.driver.lift(false);
        person.settle();
        person.settle();
        assert!(person.sees(&names::SHEET_FRAME));
        assert!(!person.sees(&names::EDITOR));
        person.driver.click(&names::SHEET_INPUT);
        person.driver.type_text("One");
    };
    start(&mut person);
    // Here it is only a key like others.
    person.driver.press("ctrl-enter");
    assert_eq!(person.kept("body"), [""; 0]);
    person.driver.click(&names::SHEET_CANCEL);
    person.settle();
    assert!(!person.sees(&names::SHEET_FRAME));
    start(&mut person);
    person.driver.click(&names::SHEET_SAVE);
    person.settle();
    assert!(!person.sees(&names::SHEET_FRAME));
    assert_eq!(person.kept("body"), ["One"]);
    let edit = person.button("edit");
    assert!(person.sees(&edit));
}

#[test]
fn the_button_goes_when_the_page_moves() {
    let mut person = Person::reads(WINDOW);
    let lines = vec![Arc::new(File {
        body: Body::Hunks(vec![Hunk {
            old: Span { start: 0, count: 0 },
            new: Span {
                start: 1,
                count: 120,
            },
            lines: (0..120)
                .map(|at| Line {
                    kind: Added,
                    text: format!("line {at}"),
                    pieces: vec![],
                })
                .collect(),
        }]),
        ..(*file("a.rs")).clone()
    })];
    person.tell(told(lines, &["one"]));
    let line = person.line();
    person.driver.move_mouse(line);
    let button = person.driver.find(&DIFF_COMMENT).expect("a button");
    assert_eq!(button.size, size(px(22.), px(22.)));
    let scroll = gpui::ScrollEvent {
        position: line,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-240.))),
        ..gpui::ScrollEvent::default()
    };
    person.driver.update(|window, cx| {
        window.dispatch_event(gpui::InputEvent::to_platform_input(scroll), cx);
    });
    assert!(!person.sees(&DIFF_COMMENT));
    // The header stays at the top, over a line.
    let header = person.driver.find(&diff_header(0)).expect("a header");
    let below = header.bottom_left() + gpui::point(px(300.), px(20.));
    for _ in 0..2 {
        person.driver.move_mouse(below);
        assert!(person.sees(&DIFF_COMMENT));
        person.driver.move_mouse(header.center());
        assert!(!person.sees(&DIFF_COMMENT));
    }
}

#[test]
fn a_comment_is_written_on_the_side_of_its_line() {
    let mut person = Person::reads(WINDOW);
    let split = Preferences {
        arrangement: Arrangement::Split,
        ..Preferences::default()
    };
    let panel = person.panel.clone();
    person.driver.update(|_, cx| {
        panel.update(cx, |panel, cx| panel.set_preferences(split, cx));
    });
    person.settle();
    let header = person.driver.find(&diff_header(0)).expect("a header");
    // Under the row that begins the lines.
    let line = header.bottom_left() + gpui::point(header.size.width * 0.75, px(18. * 1.5));
    person.driver.move_mouse(line);
    person.driver.click(&DIFF_COMMENT);
    person.settle();
    let editor = person.driver.find(&names::EDITOR).expect("an editor");
    assert!(editor.left() >= header.center().x && editor.right() <= header.right());
}

#[test]
fn an_unfinished_comment_survives_other_changes_and_sizes() {
    let mut person = Person::reads(WINDOW);
    person.start();
    person.driver.type_text("One");
    let files = ["a.rs", "b.rs", "c.rs"].map(file).to_vec();
    person.tell(told(files, &["one"]));
    assert!(person.sees(&names::EDITOR));
    person.driver.type_text("Two");
    let value = |person: &mut Person, name: &Name| person.driver.heard(name)?.value;
    let written = value(&mut person, &names::EDITOR_INPUT);
    assert_eq!(written.as_deref(), Some("OneTwo"));
    person.driver.resize(PHONE);
    person.settle();
    person.settle();
    assert!(!person.sees(&names::EDITOR));
    let written = value(&mut person, &names::SHEET_INPUT);
    assert_eq!(written.as_deref(), Some("OneTwo"));
    person.driver.resize(WINDOW);
    person.settle();
    person.settle();
    assert!(!person.sees(&names::SHEET_FRAME));
    let written = value(&mut person, &names::EDITOR_INPUT);
    assert_eq!(written.as_deref(), Some("OneTwo"));
    person.driver.click(&names::EDITOR_SAVE);
    person.settle();
    assert_eq!(person.kept("body"), ["OneTwo"]);
}

#[test]
fn a_change_of_what_is_being_sent_stays() {
    let mut person = Person::reads(WINDOW);
    person.comment("One");
    person.sent();
    person.driver.click(&names::FEEDBACK);
    let feedback = person.sent().pop().expect("it was sent");
    let edit = person.button("edit");
    person.driver.click(&edit);
    person.settle();
    person.driver.type_text("Not ");
    person.was_sent(feedback, Ok(()));
    assert_eq!(person.kept("body"), [""; 0]);
    assert!(person.sees(&names::EDITOR));
    person.driver.press("ctrl-enter");
    person.settle();
    assert_eq!(person.kept("body"), ["Not One"]);
}

#[test]
fn comments_of_a_file_that_went_away_come_back_with_it() {
    let mut person = Person::reads(WINDOW);
    person.comment("One");
    let edit = person.button("edit");
    person.tell(told(vec![file("b.rs")], &["one"]));
    assert!(!person.sees(&edit));
    // Another one can still be sent, without the first.
    person.comment("Two");
    let label = person.label(&names::FEEDBACK);
    assert_eq!(label.as_deref(), Some("Send feedback (1)"));
    person.sent();
    person.driver.click(&names::FEEDBACK);
    let feedback = person.sent().pop().expect("it was sent");
    person.was_sent(feedback, Ok(()));
    assert_eq!(person.kept("body"), ["One"]);
    person.told(&["one"]);
    assert!(person.sees(&edit));
    let label = person.label(&names::FEEDBACK);
    assert_eq!(label.as_deref(), Some("Send feedback (1)"));
}

#[test]
fn the_list_of_agents_works_with_the_keyboard() {
    let mut person = Person::reads(WINDOW);
    person.comment("One");
    person.told(&["one", "two"]);
    let two = Name::of(names::FEEDBACK_MENU.as_str(), "agent-two");
    while !person.driver.has_focus(&names::FEEDBACK) {
        person.driver.press("tab");
    }
    for _ in 0..2 {
        person.driver.press("enter");
        person.settle();
        assert!(person.sees(&two));
        person.driver.press("escape");
        person.settle();
        assert!(!person.sees(&two));
        assert!(person.driver.has_focus(&names::FEEDBACK));
    }
}
