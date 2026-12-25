//! What people do while they write, as Paseo's own tests in a browser do it.

use super::*;

const UNDO: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-z",
    Keyboard::Other => "ctrl-z",
};
const REDO: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-shift-z",
    Keyboard::Other => "ctrl-shift-z",
};
const PASTE: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-v",
    Keyboard::Other => "ctrl-v",
};

#[test]
fn an_address_is_not_the_name_of_a_file() {
    let addresses = [
        "user <12345+user@noreply.example.com>",
        "alice@example.com",
        "noreply+@example.com",
    ];
    for address in addresses {
        let mut writer = Writer::at_desk(offering());
        writer.driver.type_text(address);
        writer.driver.wait(Duration::from_secs(1));
        assert!(writer.heard().is_empty(), "{address}");
        assert!(!writer.is_there(&names::COMPLETION), "{address}");
        writer.driver.press("enter");
        assert_eq!(writer.heard(), [send(address, NOW)]);
    }
}

#[test]
fn a_file_that_was_picked_can_be_undone() {
    let mut writer = Writer::at_desk(offering());
    writer.driver.type_text("See @rea now");
    writer.driver.press("left left left left");
    writer.driver.wait(Duration::from_millis(200));
    writer.found("rea", &["README.md"]);
    writer.driver.press("enter");
    assert_eq!(writer.text(), "See \"README.md\" now");
    writer.driver.press(UNDO);
    assert_eq!(writer.text(), "See @rea now");
    writer.driver.press(REDO);
    assert_eq!(writer.text(), "See \"README.md\" now");
    writer.driver.press(UNDO);
    writer.driver.type_text(".m");
    assert_eq!(writer.text(), "See @rea.m now", "the caret is back too");
}

#[test]
fn a_command_that_was_recalled_opens_no_list_until_it_changes() {
    let mut feed = offering();
    feed.sent = Rc::from(["/fast".to_owned()]);
    let mut writer = Writer::at_desk(feed);
    writer.driver.press("up");
    assert_eq!(writer.text(), "/fast");
    assert!(!writer.is_there(&names::COMPLETION));
    writer.driver.press("backspace");
    assert!(writer.is_there(&names::COMPLETION));
}

#[test]
fn the_keys_go_around_the_list_and_start_at_the_text_again() {
    let mut writer = Writer::at_desk(offering());
    writer.driver.type_text("/");
    // The last row is the closest to the text, and the first one is after it.
    writer.driver.press("down tab");
    let first = writer.text();
    writer.driver.press(UNDO);
    writer.driver.press("backspace");
    writer.driver.type_text("/");
    writer.driver.press("tab");
    assert_ne!(writer.text(), first);

    let mut best = Writer::at_desk(offering());
    best.driver.type_text("/f");
    best.driver.press("tab");
    let mut writer = Writer::at_desk(offering());
    writer.driver.type_text("/f");
    writer.driver.press("up");
    writer.driver.type_text("i");
    writer.driver.press("backspace tab");
    let text = writer.text();
    assert_eq!(text, best.text(), "another text forgets the choice");
}

#[test]
fn a_caret_before_a_command_is_not_in_it() {
    let mut writer = Writer::at_desk(offering());
    writer.driver.type_text("/f");
    writer.driver.press("left left");
    assert!(!writer.is_there(&names::COMPLETION));
    writer.heard();
    writer.driver.press("enter");
    assert_eq!(writer.heard(), [send("/f", NOW)]);
}

#[test]
fn a_text_and_a_picture_are_pasted_together() {
    let mut writer = Writer::at_desk(feed());
    writer.driver.update(|_, cx| {
        let image = Image::from_bytes(ImageFormat::Png, b"bytes".to_vec());
        let mut both = ClipboardItem::new_string("Look".into());
        both.entries.push(gpui::ClipboardEntry::Image(image));
        cx.write_to_clipboard(both);
    });
    writer.driver.press(PASTE);
    assert_eq!(writer.text(), "Look");
    assert!(writer.is_there(&names::TRAY));
}

#[test]
fn a_long_line_that_wraps_can_be_enlarged_too() {
    let mut writer = Writer::open(PHONE, Pointer::Finger, feed());
    writer.driver.click(&names::TEXT);
    writer.driver.type_text(&"word ".repeat(30));
    assert!(writer.is_there(&names::ENLARGE));
}

#[test]
fn a_message_that_comes_back_has_its_height_without_the_caret() {
    let mut writer = Writer::open(WIDE, Pointer::Mouse, feed());
    let low = writer.at(&names::BOX)[3];
    let own = writer.own.clone();
    writer.driver.update(|window, cx| {
        own.update(cx, |own, cx| {
            own.put_back("1\n\n3\n\n5\n6", vec![], window, cx);
        });
    });
    let high = writer.at(&names::BOX)[3];
    assert!(high > low, "{high}");
    writer.driver.click(&names::TEXT);
    assert_eq!(writer.at(&names::BOX)[3], high);
}

#[test]
fn a_phone_keeps_most_of_its_screen_for_the_chat() {
    let mut writer = Writer::open(PHONE, Pointer::Finger, feed());
    writer.driver.click(&names::TEXT);
    for _ in 0..30 {
        writer.driver.press("enter");
    }
    let height = writer.at(&names::TEXT)[3];
    assert!(height <= 160., "{height}");
}

#[test]
fn what_is_selected_stays_when_the_box_gets_large_and_small() {
    let mut writer = Writer::open(PHONE, Pointer::Finger, feed());
    writer.driver.click(&names::TEXT);
    writer.driver.press("a enter b enter c d");
    writer.driver.press("shift-left");
    writer.driver.click(&names::ENLARGE);
    writer.driver.click(&names::SHRINK);
    writer.driver.type_text("!");
    assert_eq!(writer.text(), "a\nb\nc!");
}

#[test]
fn a_message_that_failed_in_the_large_box_comes_back_small() {
    let mut writer = Writer::open(PHONE, Pointer::Finger, feed());
    writer.driver.click(&names::TEXT);
    writer.driver.press("a enter b enter c");
    writer.driver.click(&names::ENLARGE);
    writer.driver.click(&names::SEND);
    writer.sent(Err("It broke"));
    assert!(!writer.is_there(&names::LARGE));
    assert_eq!(writer.text(), "a\nb\nc");
    assert_eq!(writer.label(&names::ERROR).as_deref(), Some("It broke"));
    writer.driver.click(&names::ENLARGE);
    let [_, error, _, height] = writer.at(&names::ERROR);
    assert!(error + height < writer.at(&names::SEND)[1]);
}

#[test]
fn a_list_stays_closed_after_the_controls_were_folded() {
    let mut writer = Writer::at_desk(choosing());
    writer.driver.click(&names::THINKING);
    assert!(writer.is_there(&PICKER));
    writer.driver.resize(size(px(640.), px(834.)));
    assert!(!writer.is_there(&names::THINKING));
    writer.driver.resize(WIDE);
    assert!(writer.is_there(&names::THINKING));
    assert!(!writer.is_there(&PICKER));
}

#[test]
fn the_first_key_puts_the_button_in_its_place() {
    for (size, pointer) in [(WIDE, Pointer::Mouse), (PHONE, Pointer::Finger)] {
        let mut writer = Writer::open(size, pointer, feed());
        let place = writer.at(&names::SEND);
        writer.driver.click(&names::TEXT);
        writer.driver.type_text("x");
        assert_eq!(writer.at(&names::SEND), place);
        writer.driver.press("backspace");
        assert_eq!(writer.at(&names::SEND), place);
    }
}

#[test]
fn files_leave_the_messages_that_wait_some_room() {
    let feed = Feed {
        queue: Queue {
            waiting: (0..20).map(|at| waiting(&at.to_string())).collect(),
            ..Queue::default()
        },
        ..feed()
    };
    let mut writer = Writer::open(size(px(390.), px(500.)), Pointer::Finger, feed);
    let own = writer.own.clone();
    writer
        .driver
        .update(|_, cx| own.update(cx, |own, cx| own.add(vec![file("a")], cx)));
    let [.., queue] = writer.at(&names::QUEUE);
    assert!(queue >= 90., "{queue}");
    let [_, top, _, height] = writer.at(&names::BOX);
    assert!(top + height <= 500.);
}
