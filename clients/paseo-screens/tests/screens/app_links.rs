//! Links in a chat that lead to something in the app itself.

use std::cell::RefCell;
use std::rc::Rc;

use paseo_hosts::Refusal;
use paseo_screens::{Reach, Told, names};
use paseo_ui::shell::{SettingsPage, SettingsWanted, Shell};

use super::links::{press, said};
use super::{App, agent_tab, agents, row};

/// Follows a link to an agent that is in no list.
fn follow_unknown(prepare: impl FnOnce(&mut App)) -> App {
    let mut app = said("[there](paseo://h/host/agent/gone)");
    prepare(&mut app);
    press(&mut app);
    app
}

#[test]
fn a_link_leads_to_an_agent_or_a_workspace() {
    let mut app = said("[there](paseo://h/host/agent/b)");
    app.tell_files(agents(), true);
    press(&mut app);
    assert!(app.is_there(&agent_tab("b")));

    let mut app = said("[there](paseo://h/host/workspace/two)");
    press(&mut app);
    assert!(!app.is_there(&agent_tab("a")));
    assert!(!app.is_there(&names::NEW_WORKSPACE));
}

#[test]
fn links_to_no_such_host_and_to_old_pages_lead_to_a_new_workspace() {
    for link in [
        "h/other/agent/a",
        "h/other/workspace/one",
        "open-project",
        "new",
    ] {
        let mut app = said(&format!("[there](paseo://{link})"));
        press(&mut app);
        assert!(app.is_there(&names::NEW_WORKSPACE), "{link}");
    }
    let mut app = said("[there](paseo://sessions)");
    press(&mut app);
    assert!(app.is_there(&agent_tab("a")), "it was open last");
}

#[test]
fn the_daemon_tells_where_an_unlisted_agent_works() {
    let mut app = follow_unknown(|app| *app.asked.works_in.borrow_mut() = Some("two".into()));
    assert!(app.is_there(&agent_tab("gone")));
    assert!(!app.is_there(&agent_tab("a")));

    // It is nowhere.
    let mut app = follow_unknown(|_| {});
    assert!(!app.is_there(&agent_tab("gone")));
    assert!(app.is_there(&agent_tab("a")));
}

#[test]
fn looking_for_an_agent_can_take_long_or_fail() {
    let mut app = follow_unknown(|app| app.asked.is_slow.set(true));
    assert!(app.is_there(&names::AGENT_LOOKED_UP));
    app.driver.click(&row("one"));
    assert!(!app.is_there(&names::AGENT_LOOKED_UP));

    let mut app = follow_unknown(|app| app.asked.is_broken.set(true));
    assert!(app.is_there(&names::AGENT_FAILED));
    app.asked.is_broken.set(false);
    *app.asked.works_in.borrow_mut() = Some("two".into());
    app.driver.click(&names::REACH_AGAIN);
    assert!(app.is_there(&agent_tab("gone")));

    let mut app = follow_unknown(|app| app.asked.is_broken.set(true));
    app.driver.click(&names::AWAY_BACK);
    assert!(app.is_there(&agent_tab("a")));
}

#[test]
fn an_agent_waits_for_its_host() {
    let mut app = follow_unknown(|app| app.asked.is_slow.set(true));
    let away = |reach| Told {
        is_connected: false,
        reach,
        ..App::told(agents(), false)
    };
    app.follow(away(Reach::Offline));
    assert!(app.is_there(&names::AGENT_WAITS));
    app.asked.take();
    app.driver.click(&names::REACH_AGAIN);
    assert!(app.asked.take().contains(&"reach again".to_owned()));

    app.asked.is_slow.set(false);
    *app.asked.works_in.borrow_mut() = Some("two".into());
    app.follow(App::told(agents(), true));
    assert!(app.is_there(&agent_tab("gone")));
}

#[test]
fn the_tab_of_an_agent_that_is_not_known_says_why_its_host_refuses_the_app() {
    let mut app = follow_unknown(|app| *app.asked.works_in.borrow_mut() = Some("two".into()));
    assert!(app.is_there(&names::CHAT_LOADING));

    let refused = |reason| {
        let mut told = App::told(agents(), false);
        told.reach = Reach::Refused(Refusal::new(reason, &[], Some("Not today"), "Desk"));
        told
    };
    app.follow(refused("closed"));
    assert!(app.is_there(&names::AGENT_REFUSED));
    assert!(app.is_there(&names::AGENT_REFUSED_BY));
    app.asked.take();
    app.driver.click(&names::AGENT_REACH_AGAIN);
    assert!(app.asked.take().contains(&"reach again".to_owned()));

    app.follow(refused("incorrect_password"));
    assert!(app.is_there(&names::AGENT_REFUSED_WHY));
    app.driver.click(&names::AGENT_REACH_AGAIN);
    let asked = app.asked.take();
    assert!(
        !asked.contains(&"reach again".to_owned()),
        "it would not help"
    );

    app.tell(agents());
    assert!(!app.is_there(&names::AGENT_REFUSED));
}

#[test]
fn a_link_names_a_page_of_the_settings() {
    let mut app = said("[there](paseo://settings/shortcuts)");
    let wanted = Rc::new(RefCell::new(vec![]));
    let own = wanted.clone();
    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("the shell");
        cx.subscribe(&shell, move |_, SettingsWanted(page), _| {
            own.borrow_mut().push(*page);
        })
        .detach();
    });
    press(&mut app);
    assert_eq!(*wanted.borrow(), [SettingsPage::Shortcuts]);
}
