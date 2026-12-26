//! The box while it fills its area. The places are those of Paseo's web app on a phone.

use super::*;

const THREE: &str = "enter o n e enter t w o";

/// On a phone, with three lines in the box.
fn with_lines(feed: Feed) -> Writer {
    let mut writer = Writer::open(PHONE, Pointer::Finger, feed);
    writer.driver.click(&names::TEXT);
    writer.driver.press(THREE);
    writer
}

fn enlarged(feed: Feed) -> Writer {
    let mut writer = with_lines(feed);
    writer.driver.click(&names::ENLARGE);
    assert!(writer.is_there(&names::LARGE));
    writer.heard();
    writer
}

#[test]
fn only_a_long_text_on_a_phone_can_have_the_whole_area() {
    let mut writer = Writer::open(PHONE, Pointer::Finger, feed());
    writer.driver.click(&names::TEXT);
    writer.driver.press("enter");
    assert!(!writer.is_there(&names::ENLARGE), "two lines are few");
    writer.driver.press("enter");
    assert_eq!(writer.at(&names::BOX), [16., 691., 358., 137.]);
    let [x, y, width, height] = writer.at(&names::ENLARGE);
    assert_eq!([x.round(), y, width, height], [327., 704., 44., 44.]);
    writer.driver.press("backspace");
    assert!(!writer.is_there(&names::ENLARGE));

    let mut wide = Writer::at_desk(feed());
    wide.driver.press("shift-enter shift-enter shift-enter");
    assert!(!wide.is_there(&names::ENLARGE));
}

#[test]
fn the_large_box_has_only_the_text_and_two_buttons() {
    let mut writer = with_lines(feed());
    writer.driver.click(&names::ENLARGE);
    assert_eq!(writer.heard(), [BoxEvent::Resized]);
    assert_eq!(writer.at(&names::LARGE), [0., 0., 390., 844.]);
    let [x, y, width, height] = writer.at(&names::SHRINK);
    assert_eq!([x.round(), y, width, height], [344., 16., 44., 44.]);
    assert_eq!(writer.at(&names::TEXT), [16., 72., 358., 708.]);
    assert_eq!(writer.at(&names::SEND), [338., 792., 36., 36.]);
    assert!(!writer.is_there(&names::ATTACH));

    assert!(writer.driver.has_focus(&names::TEXT), "the caret stays");
    writer.driver.type_text("!");
    writer.driver.click(&names::SHRINK);
    assert_eq!(writer.heard(), [BoxEvent::Resized]);
    assert!(!writer.is_there(&names::LARGE));
    writer.driver.type_text("?");
    assert_eq!(writer.text(), "\none\ntwo!?");
}

#[test]
fn sending_makes_the_box_small_again() {
    let mut writer = enlarged(feed());
    writer.driver.click(&names::SEND);
    assert_eq!(writer.heard(), [BoxEvent::Resized, send("one\ntwo", NOW)]);
    assert!(!writer.is_there(&names::LARGE));
}

#[test]
fn the_large_box_does_not_stop_an_agent() {
    let mut writer = enlarged(working());
    for _ in THREE.split(' ') {
        writer.driver.press("backspace");
    }
    assert_eq!(writer.text(), "");
    assert!(!writer.is_there(&names::STOP));
    writer.driver.click(&names::SEND);
    assert!(writer.heard().is_empty(), "there is nothing to send");
    assert!(writer.is_there(&names::LARGE));

    let own = writer.own.clone();
    let mut escape = || {
        let own = own.clone();
        writer
            .driver
            .update(|window, cx| own.update(cx, |own, cx| own.escape(window, cx)));
        writer.heard.take()
    };
    assert_eq!(escape(), [BoxEvent::Resized]);
    assert_eq!(escape(), [BoxEvent::Stop]);
}

#[test]
fn the_large_box_offers_nothing_while_somebody_writes() {
    let mut writer = with_lines(offering());
    writer.driver.press("enter");
    writer.driver.click(&names::ENLARGE);
    writer.heard();
    writer.driver.type_text("@ma");
    writer.driver.wait(Duration::from_secs(1));
    assert!(writer.heard().is_empty());
    writer.driver.click(&names::SHRINK);
    writer.driver.wait(Duration::from_secs(1));
    let search = |text: &str| BoxEvent::SearchFiles(text.into());
    assert_eq!(
        writer.heard(),
        [BoxEvent::Resized, search(""), search("ma")]
    );
}

#[test]
fn a_long_text_can_be_scrolled_in_the_large_box() {
    let mut writer = enlarged(feed());
    for _ in 0..60 {
        writer.driver.press("enter");
    }
    assert_eq!(writer.at(&names::TEXT), [16., 72., 358., 708.]);
}
