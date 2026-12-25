//! The panel of a worktree's setup, used without a window.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Entity, PlatformInput, ScrollDelta, ScrollEvent, point, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::theme::Preference;
use paseo_workspaces::worktree_setup::{Command, CommandState, Number, Status, WorktreeSetup};
use paseo_workspaces_view::{Observed, SetupEvent, SetupPanel, names};

struct Person {
    driver: Driver,
    panel: Entity<SetupPanel>,
    asked: Rc<RefCell<Vec<SetupEvent>>>,
}

fn command(number: i64, state: CommandState, output: Option<&str>) -> Command {
    Command {
        number: Number(number),
        text: format!("step {number}"),
        state,
        duration: (state != CommandState::Running).then(|| "3s".to_owned()),
        output: output.map(str::to_owned),
    }
}

fn setup(status: Status, commands: Vec<Command>) -> WorktreeSetup {
    WorktreeSetup {
        status,
        commands,
        problem: None,
        repository: None,
    }
}

fn blocked() -> WorktreeSetup {
    WorktreeSetup {
        repository: Some("ann/app".to_owned()),
        ..setup(Status::Blocked, vec![])
    }
}

fn lines(count: usize) -> String {
    let lines: Vec<_> = (1..=count).map(|line| format!("line {line}")).collect();
    lines.join("\n")
}

impl Person {
    fn sees(setup: Option<WorktreeSetup>) -> Self {
        Self::sees_of(Observed::Said(setup), true)
    }

    fn sees_of(observed: Observed, can_run: bool) -> Self {
        let made = Rc::new(RefCell::new(None));
        let asked = Rc::new(RefCell::new(vec![]));
        let (out, heard) = (made.clone(), asked.clone());
        let mut driver = Driver::open(
            size(px(600.), px(600.)),
            Preference::Auto,
            move |window, cx| {
                let mut panel = SetupPanel::new(cx);
                panel.tell(observed.clone(), can_run, cx);
                *out.borrow_mut() = Some(cx.entity());
                cx.subscribe_in(&cx.entity(), window, move |_, _, event, _, _| {
                    heard.borrow_mut().push(*event);
                })
                .detach();
                panel
            },
        );
        driver.wait(Duration::ZERO);
        let panel = made.take().expect("the driver drew it");
        Self {
            driver,
            panel,
            asked,
        }
    }

    fn hears(&mut self, setup: WorktreeSetup) {
        let panel = self.panel.clone();
        self.driver.update(|_, cx| {
            panel.update(cx, |panel, cx| {
                panel.tell(Observed::Said(Some(setup)), true, cx);
            });
        });
        self.driver.wait(Duration::ZERO);
    }

    fn run_ended(&mut self, result: Result<(), &'static str>) {
        let panel = self.panel.clone();
        self.driver.update(|_, cx| {
            panel.update(cx, |panel, cx| {
                panel.run_ended(result.map_err(Into::into), cx);
            });
        });
        self.driver.wait(Duration::ZERO);
    }

    fn status(&mut self) -> String {
        let heard = self.driver.heard(&names::SETUP_STATUS);
        heard.expect("a status").label.unwrap_or_default()
    }

    fn has(&mut self, name: &paseo_ui::names::Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn opens(&mut self, number: i64) {
        self.driver.click(&names::setup_command(Number(number)));
        self.driver.wait(Duration::ZERO);
    }

    fn reads(&mut self, number: i64) -> bool {
        self.has(&names::setup_log(Number(number)))
    }

    fn scrolls(&mut self, number: i64, by: f32) {
        let log = self.driver.find(&names::setup_log(Number(number)));
        let at = log.expect("a log").center();
        let event = PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
            ..ScrollEvent::default()
        });
        self.driver
            .update(|window, cx| window.dispatch_event(event, cx));
        self.driver.wait(Duration::ZERO);
    }

    fn top_of(&mut self, name: &paseo_ui::names::Name) -> f32 {
        f32::from(self.driver.find(name).expect("it is there").top())
    }
}

#[test]
fn it_waits_until_something_is_known() {
    let mut person = Person::sees(None);
    assert!(person.has(&names::SETUP_WAITS));
    assert_eq!(person.status(), "Waiting for setup output");
    person.hears(setup(Status::Running, vec![]));
    assert!(person.has(&names::SETUP_WAITS));
    assert_eq!(person.status(), "Running");
    person.hears(setup(Status::Completed, vec![]));
    assert!(!person.has(&names::SETUP_WAITS));
    assert!(person.has(&names::SETUP_NOTHING));
}

#[test]
fn a_daemon_that_cannot_tell_says_so() {
    let mut person = Person::sees_of(Observed::Unsupported, false);
    let heard = person.driver.heard(&names::SETUP_UNKNOWN).unwrap();
    let title = "Update the host to view workspace setup details";
    assert_eq!(heard.label.as_deref(), Some(title));
    let mut person = Person::sees_of(Observed::Failed("No such workspace".into()), true);
    let heard = person.driver.heard(&names::SETUP_UNKNOWN).unwrap();
    assert_eq!(heard.label.as_deref(), Some("No such workspace"));
    assert!(!person.has(&names::SETUP_WAITS));
}

#[test]
fn the_output_of_the_command_that_runs_is_open() {
    use CommandState::{Completed, Running};
    let first = command(1, Running, Some("one"));
    let mut person = Person::sees(Some(setup(Status::Running, vec![first])));
    assert!(person.reads(1));
    let commands = vec![
        command(1, Completed, Some("one")),
        command(2, Running, None),
    ];
    person.hears(setup(Status::Running, commands));
    assert!(!person.reads(1));
    assert!(person.reads(2));
    person.opens(2);
    assert!(person.reads(2), "it printed nothing yet");
    person.opens(1);
    assert!(person.reads(1) && person.reads(2));
    person.opens(1);
    assert!(!person.reads(1));
    let heard = person.driver.heard(&names::setup_command(Number(1)));
    assert_eq!(heard.unwrap().label.as_deref(), Some("step 1 3s"));
}

#[test]
fn a_problem_is_with_its_command_or_below_all() {
    let failed = |state| WorktreeSetup {
        problem: Some("It ended with code 2".to_owned()),
        ..setup(Status::Failed, vec![command(1, state, Some("oh"))])
    };
    let mut person = Person::sees(Some(failed(CommandState::Failed)));
    assert!(person.has(&names::setup_problem(Number(1))));
    assert!(!person.has(&names::SETUP_PROBLEM));
    person.opens(1);
    assert!(!person.has(&names::setup_problem(Number(1))));
    person.hears(failed(CommandState::Completed));
    assert!(person.has(&names::SETUP_PROBLEM));
}

#[test]
fn a_blocked_setup_runs_only_if_somebody_wants_it() {
    let mut person = Person::sees(Some(blocked()));
    assert!(person.asked.borrow().is_empty());
    person.driver.click(&names::SETUP_RUN);
    person.driver.click(&names::SETUP_RUN);
    assert_eq!(*person.asked.borrow(), [SetupEvent::Run]);
    person.run_ended(Err("It runs already"));
    let heard = person.driver.heard(&names::SETUP_NOT_STARTED).unwrap();
    assert_eq!(heard.label.as_deref(), Some("It runs already"));
    person.driver.click(&names::SETUP_RUN);
    person.driver.wait(Duration::ZERO);
    assert!(!person.has(&names::SETUP_NOT_STARTED));
    assert_eq!(person.asked.borrow().len(), 2);
    person.hears(setup(Status::Running, vec![]));
    assert!(!person.has(&names::SETUP_BLOCKED));
    person.run_ended(Err("Too late"));
    person.hears(blocked());
    assert!(!person.has(&names::SETUP_NOT_STARTED));
}

#[test]
fn an_older_daemon_does_not_run_it() {
    let mut person = Person::sees_of(Observed::Said(Some(blocked())), false);
    assert!(person.has(&names::SETUP_BLOCKED));
    assert!(!person.has(&names::SETUP_RUN));
}

#[test]
fn a_long_output_scrolls_by_itself_before_the_panel_does() {
    let output = lines(60);
    let commands = (1..=2)
        .map(|number| command(number, CommandState::Completed, Some(&output)))
        .collect();
    let mut person = Person::sees(Some(setup(Status::Completed, commands)));
    let log = names::setup_log(Number(2));
    let height = person.driver.find(&log).unwrap().size.height;
    assert_eq!(height, px(400.));
    person.opens(1);
    let first = names::setup_command(Number(1));
    let before = person.top_of(&first);
    person.scrolls(1, 100.);
    assert_eq!(person.top_of(&first), before);
    person.scrolls(1, 5000.);
    assert_eq!(person.top_of(&first), before);
    person.scrolls(1, 100.);
    assert_eq!(person.top_of(&first), before - 100.);
}
