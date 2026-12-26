//! Commands and files that the message box offers.

use super::*;

use paseo_client::chat::{Content, Reply};

use super::rewind::{FRAME, ROW, show_row};

#[test]
fn a_command_is_offered_as_soon_as_the_chat_is_open() {
    let mut app = App::open(WIDE);
    *app.asked.commands.borrow_mut() = Ok(vec!["fast".into(), "fast".into()]);
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.driver.click(&row("one"));
    app.load("a", Status::Ready, true);
    assert_eq!(app.asked.asked_commands.take(), ["a"]);
    app.driver.type_text("/fa");
    assert!(app.is_there(&composer::completion("/fast")));
    app.driver.press("enter");
    assert_eq!(app.written(), "/fast ");
    // News of the chat are no reason to ask again.
    app.load("a", Status::Ready, true);
    assert!(app.asked.asked_commands.take().is_empty());
}

#[test]
fn a_command_in_a_reply_is_written_into_the_box() {
    let mut app = App::open(WIDE);
    *app.asked.commands.borrow_mut() = Ok(vec!["fast".into()]);
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.driver.click(&row("one"));
    let said_so = Reply {
        text: "`/fast`".into(),
        message_id: None,
    };
    show_row(&mut app, Content::Reply(said_so));
    app.driver.wait(FRAME);
    // The card of the workspace goes with the mouse.
    app.driver.hover(&composer::TEXT);
    app.driver.wait(Duration::from_secs(1));
    let reply = app.driver.find(&chat::reply(ROW)).expect("the reply");
    let command = reply.origin + point(px(20.), px(24.));
    app.driver.type_text("Now");
    app.driver.click_at(command);
    assert_eq!(app.written(), "Now /fast ");
    assert!(app.driver.has_focus(&composer::TEXT));
    app.driver.click_at(command);
    assert_eq!(app.written(), "Now /fast /fast ");
}

#[test]
fn commands_that_do_not_come_are_asked_for_again() {
    let mut app = App::open(WIDE);
    *app.asked.commands.borrow_mut() = Err("It took too long".into());
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.driver.click(&row("one"));
    app.load("a", Status::Ready, true);
    app.driver.type_text("/");
    app.driver.wait(Duration::from_millis(300));
    assert!(app.is_there(&composer::COMPLETION_LOADING));
    app.driver.wait(Duration::from_secs(7));
    assert_eq!(app.asked.asked_commands.take().len(), 4);
    assert!(app.is_there(&composer::COMPLETION_ERROR));
    *app.asked.commands.borrow_mut() = Ok(vec!["fast".into()]);
    app.driver.click(&composer::COMPLETION_RETRY);
    assert!(app.is_there(&composer::completion("/fast")));
    assert!(app.driver.has_focus(&composer::TEXT));
}

#[test]
fn a_file_of_the_workspace_can_be_named() {
    let mut app = App::open_chat(Turn::default());
    app.driver.type_text("See @be");
    app.driver.wait(Duration::from_millis(200));
    assert_eq!(app.asked.take(), ["search / for ", "search / for be"]);
    app.driver.press("up enter");
    assert_eq!(app.written(), "See \"docs\"");
}
