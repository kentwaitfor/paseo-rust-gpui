//! A workspace whose host can't be reached.

use std::cell::{Cell, RefCell};

use paseo_hosts::Refusal;
use paseo_new_tab_view::names as new_tab;
use paseo_screens::Reach;
use paseo_ui::names::EXPLORER_TOGGLE;
use paseo_ui::shell::{AboutRefusal, RefusalWanted};
use paseo_workspaces_view::names::HEADER_REFUSAL;

use super::explorer::in_git;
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

/// What the user wants of the sheet about a refusal, from now on.
fn refusals_wanted(app: &mut App) -> Rc<RefCell<Vec<AboutRefusal>>> {
    let wanted = Rc::new(RefCell::new(vec![]));
    let own = wanted.clone();
    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("the shell");
        cx.subscribe(&shell, move |_, wanted: &RefusalWanted, _| {
            own.borrow_mut().push(wanted.wish);
        })
        .detach();
    });
    wanted
}

#[test]
fn the_header_says_that_the_host_refuses_the_app() {
    for size in [WIDE, PHONE] {
        let mut app = App::open(WIDE);
        app.tell(agents());
        app.driver.click(&row("one"));
        app.driver.resize(size);
        assert!(!app.is_there(&HEADER_REFUSAL));

        let mut told = App::told(agents(), false);
        let why = Refusal::new("incorrect_password", &[], None, "Desk");
        told.reach = Reach::Refused(why);
        app.follow(told);
        let wanted = refusals_wanted(&mut app);
        app.driver.click(&HEADER_REFUSAL);
        assert_eq!(wanted.take(), [AboutRefusal::Show]);

        app.tell(agents());
        assert!(!app.is_there(&HEADER_REFUSAL));
    }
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
    let wanted = refusals_wanted(&mut app);
    app.asked.take();
    app.driver.click(&names::REACH_AGAIN);
    assert_eq!(wanted.take(), [AboutRefusal::Show]);
    assert!(!app.asked.take().contains(&"reach again".to_owned()));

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
fn a_new_tab_stays_while_the_host_is_away() {
    let mut app = App::open(WIDE);
    app.tell(vec![]);
    app.driver.click(&row("two"));
    app.list("two", &[]);
    assert!(!app.is_there(&names::WORKSPACE_LOADING));
    let mut told = App::told(vec![], false);
    told.directory.agents_progress = Progress::Loading;
    told.host = None;
    app.follow(told);
    assert!(!app.is_there(&names::WORKSPACE_LOADING));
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

#[test]
fn a_new_tab_offers_the_same_after_a_wrong_password() {
    let mut app = App::open(WIDE);
    app.tell_files(vec![], true);
    app.driver.click(&row("one"));
    app.list("one", &[]);
    app.show_checkout(in_git());
    assert!(app.is_there(&new_tab::launch(paseo_workspaces::Launch::Diff)));
    // The app connects anew, which the daemon refuses again.
    app.add_host(&host());
    let why = Refusal::new("incorrect_password", &[], None, "Desk");
    app.follow(Told {
        // The app keeps the list of the workspaces itself.
        directory: directory_in("/repo", vec![], &["one", "two"]),
        ..away(Reach::Refused(why))
    });
    assert!(app.is_there(&new_tab::launch(paseo_workspaces::Launch::Diff)));
}

#[test]
fn a_host_that_was_connected_anew_has_the_right_side_too() {
    let mut app = started_again();
    app.follow(away(Reach::Offline));
    assert!(!app.is_there(&EXPLORER_TOGGLE));
    // Such as with another password.
    app.add_host(&host());
    app.tell(agents());
    assert!(app.is_there(&agent_tab("a")));
    assert!(app.is_there(&EXPLORER_TOGGLE));
}
