//! What an agent runs in the background, above its message box.

use std::cell::RefCell;
use std::collections::BTreeMap;

use paseo_client::background_work::{Item, Kind, Progress, Shown, StopToken, Stopping, Wish, Work};
use paseo_client::chat::Time;
use paseo_screens::BackgroundWork;

use super::*;

/// What the user wanted.
pub(crate) type Wishes = RefCell<Vec<Wish>>;

impl BackgroundWork for Asked {
    fn act_on_background_work(&self, agent: &AgentId, wish: Wish) {
        assert_eq!(agent.as_str(), "a");
        self.background_work.borrow_mut().push(wish);
    }
}

fn token(name: &str) -> StopToken {
    StopToken(name.into())
}

fn build() -> Item {
    Item {
        id: "1".into(),
        kind: Kind::Shell,
        description: Some("Build the app".into()),
        command: Some("make".into()),
        since: Time::parse(TIME),
        can_stop: true,
        token: Some(token("build")),
    }
}

fn ready(items: Vec<Item>) -> Work {
    Work {
        progress: Progress::Ready,
        items: Some(items.into()),
        ..Work::default()
    }
}

fn stop(work: &mut Work, how: Stopping) {
    work.stops = BTreeMap::from([(token("build"), (how, build()))]).into();
}

impl App {
    /// The daemon says of agent "a" that it runs one thing, and nothing of "b".
    fn with_background_work() -> Self {
        let mut app = Self::open(WIDE);
        let busy = json!({ "backgroundWork": { "count": 2, "runningCount": 1 } });
        app.tell(vec![
            agent("a", "one", &busy),
            agent("b", "one", &json!({})),
        ]);
        app.driver.click(&row("one"));
        app.driver.click(&agent_tab("a"));
        app.load("a", Status::Ready, true);
        app
    }

    fn show_work(&mut self, work: Work) {
        let shown = Shown {
            agents: BTreeMap::from([("a".to_owned(), work)]),
        };
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_background_work(&host(), shown, window, cx);
            });
        });
    }

    fn says(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }

    fn wishes(&self) -> Vec<Wish> {
        self.asked.background_work.take()
    }
}

#[test]
fn background_work_is_above_the_box_of_its_agent() {
    let mut app = App::with_background_work();
    let pill = |app: &mut App| app.says(&list::BACKGROUND);
    assert_eq!(pill(&mut app).as_deref(), Some("1 background task"));
    app.driver.click(&list::BACKGROUND);
    let waits = "Waiting for background work details";
    assert_eq!(app.says(&list::BACKGROUND_NOTE).as_deref(), Some(waits));

    app.show_work(ready(vec![
        build(),
        Item {
            token: None,
            ..build()
        },
    ]));
    assert_eq!(pill(&mut app).as_deref(), Some("2 background tasks"));
    assert!(!app.is_there(&list::BACKGROUND_NOTE));
    let line = Name::of(list::BACKGROUND_ITEM, "build");
    assert_eq!(app.says(&line).as_deref(), Some("Build the app"));
    // Nothing tells the daemon how to stop the other one.
    assert!(app.is_there(&Name::of(list::BACKGROUND_ITEM, "1")));
    assert!(!app.is_there(&Name::of(list::STOP_BACKGROUND, "1")));

    app.driver.press("escape");
    app.driver.click(&agent_tab("b"));
    app.load("b", Status::Ready, true);
    assert_eq!(pill(&mut app), None);
    app.driver.click(&agent_tab("a"));
    app.load("a", Status::Ready, true);
    app.show_work(ready(vec![]));
    assert_eq!(pill(&mut app), None);
}

#[test]
fn background_work_can_be_stopped() {
    let mut app = App::with_background_work();
    let mut work = ready(vec![build()]);
    app.show_work(work.clone());
    app.driver.click(&list::BACKGROUND);
    let button = Name::of(list::STOP_BACKGROUND, "build");
    assert_eq!(app.says(&button).as_deref(), Some("Stop Build the app"));
    app.driver.click(&button);
    assert_eq!(app.wishes(), [Wish::Stop(token("build"))]);
    assert!(app.is_there(&list::BACKGROUND_PANEL));

    stop(&mut work, Stopping::Asked);
    app.show_work(work.clone());
    stop(&mut work, Stopping::Failed);
    app.show_work(work.clone());
    assert!(app.is_there(&button));
    app.driver.press("escape");
    assert!(!app.is_there(&list::BACKGROUND_PANEL));
    app.driver.click(&list::BACKGROUND);
    stop(&mut work, Stopping::Asked);
    app.show_work(work.clone());
    app.driver.click(&button);
    assert_eq!(app.wishes(), [], "it is asked for already");

    work.items = Some([].into());
    app.show_work(work.clone());
    assert!(!app.is_there(&button));
    stop(&mut work, Stopping::Failed);
    app.show_work(work);
    app.driver
        .click(&Name::of(list::DISMISS_BACKGROUND, "build"));
    assert_eq!(app.wishes(), [Wish::Dismiss(token("build"))]);
}

#[test]
fn a_list_of_background_work_that_failed_can_be_loaded_again() {
    let mut app = App::with_background_work();
    app.show_work(Work {
        progress: Progress::Failed,
        ..Work::default()
    });
    let pill = app.says(&list::BACKGROUND);
    assert_eq!(pill.as_deref(), Some("2 background tasks"));
    app.driver.click(&list::BACKGROUND);
    app.driver.click(&list::RETRY_BACKGROUND);
    assert_eq!(app.wishes(), [Wish::Retry]);
    assert!(app.is_there(&list::BACKGROUND_PANEL));
}

#[test]
fn the_list_of_background_work_is_as_high_as_its_wrapped_texts() {
    let mut app = App::with_background_work();
    let long = Item {
        description: Some("Wait for the checks of a pull request. ".repeat(8)),
        ..build()
    };
    app.show_work(ready(vec![long]));
    app.driver.click(&list::BACKGROUND);
    let mut place = |name: &Name| app.driver.find(name).expect("it is open");
    let line = place(&Name::of(list::BACKGROUND_ITEM, "build"));
    let panel = place(&list::BACKGROUND_PANEL);
    assert!(line.size.height > px(60.), "it wraps");
    assert!(line.bottom() < panel.bottom(), "{line:?} {panel:?}");
}
