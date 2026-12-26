//! What the daemons hear of where the user is.

use paseo_client::presence::Focus;
use paseo_workspaces_view::names as list;

use super::hosts::SECOND;
use super::settings::{leave_settings, open_settings};
use super::*;

fn with_agent(id: &str) -> Focus {
    Focus {
        agent: Some(id.into()),
        terminal: None,
    }
}

fn with_terminal(id: &str) -> Focus {
    Focus {
        agent: None,
        terminal: Some(id.into()),
    }
}

impl App {
    fn focuses(&self) -> Vec<Focus> {
        self.asked.focuses.take()
    }
}

#[test]
fn the_daemon_hears_which_tab_the_user_is_with() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    assert_eq!(app.focuses(), []);
    app.driver.click(&row("one"));
    app.list("one", &["t"]);
    assert_eq!(app.focuses(), [with_agent("a")]);
    app.driver.click(&terminal("t"));
    assert_eq!(app.focuses(), [with_terminal("t")]);

    open_settings(&mut app);
    assert_eq!(app.focuses(), [Focus::default()]);
    leave_settings(&mut app);
    assert_eq!(app.focuses(), [with_terminal("t")]);
}

#[test]
fn a_terminal_in_the_explorer_counts_beside_the_chat_once_it_has_the_keyboard() {
    let mut app = App::open_chat(Turn::default());
    app.tell_files(agents(), true);
    app.list("one", &["t"]);
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.driver.click(&terminal("t"));
    app.focuses();
    // It takes the keyboard, and the agent comes to see in its place.
    app.drag_tab(&terminal("t"), &list::EXPLORER_TABS);
    let both = Focus {
        agent: Some("a".into()),
        terminal: Some("t".into()),
    };
    assert_eq!(app.focuses().last(), Some(&both));
    // Also while the user writes to the agent.
    app.load("a", Status::Ready, true);
    app.driver.click(&composer::TEXT);
    assert_eq!(app.focuses(), []);
    app.driver.click(&agent_tab("b"));
    assert_eq!(app.focuses(), [with_agent("b")]);
}

#[test]
fn only_the_host_of_the_open_workspace_hears_where_the_user_is() {
    let mut app = App::open_chat(Turn::default());
    app.add_second();
    app.focuses();
    app.turn_to(SECOND);
    // The first one hears that the user left before the second one hears where they are.
    assert_eq!(app.focuses(), [Focus::default(), with_agent("a")]);
}
