//! Going on with a chat in a tab of its own.

use paseo_attachments_view::names as attached;
use paseo_client::chat::{Content, Reply};

use super::rewind::{ROW, show_row};
use super::*;

/// One that somebody can fork after its reply.
pub(crate) fn open_forkable(kept: &Rc<Memory>) -> App {
    let mut app = App::open_again(WIDE, kept);
    let said = json!({ "cwd": "/deep", "model": "large", "currentModeId": "do" });
    app.tell(vec![agent("a", "one", &said)]);
    app.driver.click(&row("one"));
    app.look_away();
    let reply = Reply {
        text: "Done".into(),
        message_id: Some("r".into()),
    };
    show_row(&mut app, Content::Reply(reply));
    app.asked.take();
    app
}

fn fork(app: &mut App) {
    app.driver.click(&chat::fork(ROW));
    app.driver.click(&chat::FORK_IN_TAB);
    app.driver.wait(Duration::from_millis(16));
}

#[test]
fn a_fork_goes_on_in_a_tab_with_what_was_said() {
    let kept = Rc::new(Memory::default());
    let mut app = open_forkable(&kept);
    fork(&mut app);
    let asked = app.asked.take();
    assert_eq!(asked, [r#"fork a at Message("r")"#, "view nothing"]);
    assert!(!app.is_there(&chat::FORK_MENU));
    let draft = app.draft();
    let Subject::Draft(id) = &draft else {
        panic!("{draft:?} is no draft");
    };
    let said = attached::chip(&format!("composer-{id}"), "chat_history");
    assert!(app.is_there(&said));
    assert_eq!(app.asked.folders.take().pop(), Some(Some("/deep".into())));

    // Its choices are those of the other agent.
    app.provide_in("/deep");
    assert_eq!(app.model(), "Select model (large)");
    assert!(app.driver.has_focus(&composer::TEXT));
    app.driver.type_text("Go on");
    app.asked.take();
    app.driver.press("enter");
    let started = "start mock large do in one /deep: Go on";
    assert_eq!(app.asked.take(), [started, "with We talked"]);
    app.finish(Err(Failure::TimedOut("It took too long".into())));
    assert!(app.is_there(&said), "it comes back with the message");
}

#[test]
fn a_fork_keeps_its_choices_over_a_restart_but_not_what_was_said() {
    let kept = Rc::new(Memory::default());
    let mut app = open_forkable(&kept);
    fork(&mut app);
    let draft = app.draft();
    let mut app = App::open_again(WIDE, &kept);
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.provide_in("/deep");
    assert_eq!(app.model(), "Select model (large)");
    let Subject::Draft(id) = &draft else {
        panic!("{draft:?} is no draft");
    };
    assert!(!app.is_there(&attached::chip(&format!("composer-{id}"), "chat_history")));
}

#[test]
fn a_fork_without_a_message_closes_at_once() {
    let mut app = open_forkable(&Rc::default());
    fork(&mut app);
    let draft = app.draft();
    app.driver.hover(&list::tab(&draft));
    app.driver.click(&list::close_tab(&draft));
    assert!(!app.is_there(&YES));
    assert!(!app.is_there(&list::tab(&draft)));
}

#[test]
fn a_fork_that_fails_says_why() {
    let mut app = open_forkable(&Rc::default());
    app.asked.is_broken.set(true);
    fork(&mut app);
    assert_eq!(app.said(), "It took too long");
    assert!(!app.is_there(&chat::FORK_MENU));
    assert_eq!(app.asked.take(), [r#"fork a at Message("r")"#]);
}
