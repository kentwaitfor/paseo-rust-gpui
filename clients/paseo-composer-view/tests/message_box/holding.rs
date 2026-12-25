//! A long press on the button that sends.

use super::*;

const SHORT: Duration = Duration::from_millis(400);
const LONG: Duration = Duration::from_millis(600);

fn hint(writer: &mut Writer) -> Option<String> {
    writer.driver.heard(&names::SEND)?.description
}

#[test]
fn a_long_press_sends_the_other_way() {
    let mut writer = Writer::at_desk(working());
    writer.driver.type_text("one");
    assert_eq!(hint(&mut writer).as_deref(), Some("Long press to queue"));
    writer.driver.hold(&names::SEND, SHORT);
    assert_eq!(writer.heard(), [send("one", NOW)], "that is a click");
    writer.sent(Ok(()));

    writer.driver.type_text("two");
    writer.driver.hold(&names::SEND, LONG);
    assert_eq!(writer.heard(), [send("two", When::Later)], "and no click");
    writer.sent(Ok(()));

    // The next click counts again. As in Paseo, only a click brings the caret back into the box.
    assert!(!writer.driver.has_focus(&names::TEXT));
    writer.driver.click(&names::TEXT);
    writer.driver.type_text("three");
    writer.driver.click(&names::SEND);
    assert_eq!(writer.heard(), [send("three", NOW)]);
}

#[test]
fn it_sends_as_always_while_the_agent_does_nothing() {
    let mut writer = Writer::at_desk(feed());
    writer.driver.type_text("one");
    assert_eq!(hint(&mut writer), None);
    writer.driver.hold(&names::SEND, LONG);
    assert_eq!(writer.heard(), [send("one", NOW)]);
}

#[test]
fn a_mouse_that_leaves_the_button_sends_nothing() {
    let mut writer = Writer::at_desk(working());
    writer.driver.type_text("one");
    writer.driver.drag(&names::SEND, -60);
    writer.driver.wait(LONG);
    assert!(writer.heard().is_empty());
}

#[test]
fn a_finger_can_stay_on_it_too() {
    let mut writer = Writer::open(PHONE, Pointer::Finger, working());
    writer.driver.click(&names::TEXT);
    writer.driver.type_text("one");
    let place = writer.driver.find(&names::SEND).expect("it is there");
    writer.driver.touch(place.center(), &[], SHORT);
    writer.driver.wait(LONG);
    assert_eq!(writer.heard(), [send("one", When::Later)]);
    writer.driver.lift(false);
    assert!(writer.heard().is_empty());
}

#[test]
fn while_a_message_is_on_its_way_only_a_click_counts() {
    let mut writer = Writer::at_desk(working());
    writer.driver.type_text("one");
    writer.driver.press("enter");
    writer.heard();
    // The first one is still on its way.
    writer.driver.type_text("two");
    assert_eq!(hint(&mut writer), None);
    writer.driver.hold(&names::SEND, LONG);
    assert_eq!(writer.heard(), [BoxEvent::Stop], "as with a click");
}
