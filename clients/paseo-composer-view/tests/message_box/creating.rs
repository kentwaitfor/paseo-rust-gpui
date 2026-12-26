//! The box for the first agent of a new workspace.

use paseo_composer_view::Purpose;

use super::*;

fn creating(feed: Feed) -> Feed {
    Feed {
        purpose: Purpose::Create { is_blocked: false },
        ..feed
    }
}

#[test]
fn a_workspace_can_begin_with_nothing_written() {
    let mut writer = Writer::at_desk(creating(feed()));
    let label = writer.label(&names::CREATE);
    assert_eq!(label.as_deref(), Some("Create"));
    writer.driver.click(&names::CREATE);
    assert_eq!(writer.heard(), [send("", NOW)]);
}

#[test]
fn the_text_stays_until_the_workspace_is_there() {
    let mut writer = Writer::at_desk(creating(feed()));
    writer.driver.type_text("Go");
    writer.driver.press("enter");
    assert_eq!(writer.heard(), [send("Go", NOW)]);
    assert_eq!(writer.text(), "Go");
    // Nothing is made twice.
    writer.driver.press("enter");
    assert!(writer.heard().is_empty());

    let own = writer.own.clone();
    writer
        .driver
        .update(|window, cx| own.update(cx, |own, cx| own.hand_over(window, cx)));
    assert_eq!(writer.text(), "");
    writer.sent(Err("It broke"));
    assert_eq!(writer.text(), "Go", "the agent did not start");
}

#[test]
fn a_workspace_that_was_not_made_can_be_tried_again() {
    let mut writer = Writer::at_desk(creating(feed()));
    writer.driver.type_text("Go");
    writer.driver.press("enter");
    writer.heard();
    writer.sent(Err("It broke"));
    assert_eq!(writer.text(), "Go");
    writer.driver.click(&names::CREATE);
    assert_eq!(writer.heard(), [send("Go", NOW)]);
}

#[test]
fn a_workspace_waits_for_what_its_text_links_to() {
    let mut writer = Writer::at_desk(creating(in_repository()));
    writer
        .driver
        .type_text("https://gitlab.com/some/thing/-/merge_requests/7");
    writer.driver.wait(Duration::from_millis(310));
    writer.heard();
    writer.driver.press("enter");
    assert!(writer.heard().is_empty(), "it is still looked for");
    writer.found_references("7", vec![merge_request()]);
    let found = BoxEvent::FoundChange(Box::new(merge_request()));
    assert_eq!(writer.heard(), [found]);
    writer.driver.press("enter");
    assert!(matches!(&writer.heard()[..], [BoxEvent::Send { items, .. }] if items.len() == 1));
}

#[test]
fn nothing_is_made_while_another_one_is_on_its_way() {
    let mut feed = feed();
    feed.purpose = Purpose::Create { is_blocked: true };
    let mut writer = Writer::at_desk(feed);
    writer.driver.type_text("Go");
    writer.driver.press("enter");
    writer.driver.click(&names::CREATE);
    assert!(writer.heard().is_empty());
}
