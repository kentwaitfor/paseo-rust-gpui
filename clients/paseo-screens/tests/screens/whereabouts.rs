//! What the daemons hear of where the user is.

use paseo_client::presence::Focus;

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
fn only_the_host_of_the_open_workspace_hears_where_the_user_is() {
    let mut app = App::open_chat(Turn::default());
    app.add_second();
    app.focuses();
    app.turn_to(SECOND);
    // The first one hears that the user left before the second one hears where they are.
    assert_eq!(app.focuses(), [Focus::default(), with_agent("a")]);
}
