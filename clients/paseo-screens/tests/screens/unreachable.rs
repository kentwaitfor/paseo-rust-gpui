//! A workspace whose host can't be reached.

use std::cell::Cell;

use paseo_hosts::Refusal;
use paseo_screens::Reach;

use super::*;

/// The app was closed while the first workspace was open, and its host has not said anything yet.
fn started_again() -> App {
    let kept = Rc::new(Memory::default());
    let mut app = App::open_again(WIDE, &kept);
    app.tell(agents());
    app.driver.click(&row("one"));
    drop(app);
    App::open_again(WIDE, &kept)
}

fn away(reach: Reach) -> Told {
    Told {
        host: None,
        is_connected: false,
        reach,
        name: Some("Desk".into()),
        ..Told::default()
    }
}

#[test]
fn it_says_that_the_host_cannot_be_reached_until_it_can() {
    let mut app = started_again();
    app.follow(away(Reach::Connecting));
    assert!(!app.is_there(&names::UNREACHABLE));

    app.follow(away(Reach::Failed("Nobody is there".into())));
    assert!(app.is_there(&names::UNREACHABLE));
    assert!(app.is_there(&names::AWAY_PROBLEM));
    assert!(!app.is_there(&agent_tab("a")));
    app.asked.take();
    app.driver.click(&names::REACH_AGAIN);
    assert!(app.asked.take().contains(&"reach again".to_owned()));

    app.follow(away(Reach::Connecting));
    assert!(app.is_there(&names::WORKSPACE_LOADING));
    app.follow(away(Reach::Offline));
    assert!(app.is_there(&names::UNREACHABLE));
    assert!(!app.is_there(&names::AWAY_PROBLEM));

    app.tell(agents());
    assert!(!app.is_there(&names::UNREACHABLE));
    assert!(app.is_there(&agent_tab("a")));
}

#[test]
fn a_host_that_refuses_the_app_says_why() {
    let mut app = started_again();
    let refusal = |reason| Reach::Refused(Refusal::new(reason, &[], Some("Not today"), "Desk"));
    app.follow(away(refusal("closed")));
    assert!(app.is_there(&names::REFUSED));
    assert!(app.is_there(&names::REFUSED_BY));
    assert!(app.is_there(&names::REACH_AGAIN));

    // Trying again would not help.
    app.follow(away(refusal("incorrect_password")));
    assert!(app.is_there(&names::REFUSED_WHY));
    assert!(!app.is_there(&names::REACH_AGAIN));

    let asked = Rc::new(Cell::new(false));
    let own = asked.clone();
    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("the shell");
        cx.subscribe(&shell, move |_, asked, _| {
            own.set(own.get() || matches!(asked, paseo_ui::shell::Asked::DaemonSettings));
        })
        .detach();
    });
    app.driver.click(&names::MANAGE_HOST);
    assert!(asked.get());
}

#[test]
fn a_workspace_that_is_known_stays_while_its_host_is_away() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    let mut told = App::told(agents(), false);
    told.reach = Reach::Failed("It ended".into());
    app.follow(told);
    assert!(!app.is_there(&names::UNREACHABLE));
    assert!(app.is_there(&agent_tab("a")));
}
