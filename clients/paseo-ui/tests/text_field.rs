//! Writes in a text field as a person would. In these tests every character is equally wide.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    ClipboardItem, Context, Entity, EntityInputHandler, Modifiers, Pixels, Size, Window, div, px,
    size,
};
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::Preference;

const WINDOW: Size<Pixels> = size(px(400.), px(300.));
const FIELD: Name = Name::new("field");
const ROW: f32 = 20.;
const LINES: Kind = Kind::Lines {
    least: px(40.),
    most: px(100.),
};

struct Form {
    field: Entity<TextField>,
    width: Pixels,
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let field = div().w(self.width).child(self.field.clone());
        div().text_size(px(15.)).line_height(px(ROW)).child(field)
    }
}

struct Writer {
    driver: Driver,
    field: Entity<TextField>,
    heard: Rc<RefCell<Vec<TextFieldEvent>>>,
}

impl Writer {
    fn new(kind: Kind) -> Self {
        Self::with(kind, Keyboard::Other, |field| field)
    }

    fn with(
        kind: Kind,
        keyboard: Keyboard,
        adjust: impl FnOnce(TextField) -> TextField + 'static,
    ) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let (out, events) = (made.clone(), heard.clone());
        let device = Device {
            keyboard,
            ..Device::forgetful()
        };
        let driver = Driver::open_on(device, WINDOW, Preference::Auto, move |window, cx| {
            let field = cx.new(|cx| adjust(TextField::new(FIELD, "Message", kind, window, cx)));
            cx.subscribe(&field, move |_, _, event: &TextFieldEvent, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
            out.replace(Some(field.clone()));
            Form {
                field,
                width: px(200.),
            }
        });
        let field = made.take().expect("it was made");
        let mut writer = Self {
            driver,
            field,
            heard,
        };
        writer.focus();
        writer.heard.take();
        writer
    }

    /// Changes the field as its owner or the system does.
    fn field<R>(
        &mut self,
        change: impl FnOnce(&mut TextField, &mut Window, &mut Context<TextField>) -> R,
    ) -> R {
        let field = self.field.clone();
        self.driver
            .update(|window, cx| field.update(cx, |field, cx| change(field, window, cx)))
    }

    fn focus(&mut self) {
        self.field(|field, window, cx| field.focus(window, cx));
    }

    fn set(&mut self, text: &str) {
        self.field(|field, window, cx| field.set_text(text, window, cx));
    }

    /// The text with `|` where the caret is, or `[` and `]` around what is selected.
    fn shown(&mut self) -> String {
        self.field(|field, _, _| {
            let (text, range) = (field.text(), field.selection());
            let (before, after) = (&text[..range.start], &text[range.end..]);
            if range.is_empty() {
                format!("{before}|{after}")
            } else {
                format!("{before}[{}]{after}", &text[range])
            }
        })
    }

    fn after(&mut self, keys: &str) -> String {
        self.driver.press(keys);
        self.shown()
    }

    fn height(&mut self) -> f32 {
        self.driver
            .find(&FIELD)
            .expect("it is there")
            .size
            .height
            .into()
    }

    /// How wide a character is here.
    fn letter(&mut self) -> Pixels {
        self.set("aa");
        self.field(|field, window, cx| {
            let place = |at: usize, field: &mut TextField, window: &mut Window, cx: &mut _| {
                let bounds = field.bounds_for_range(at..at, Default::default(), window, cx);
                bounds.expect("a place").origin.x
            };
            place(1, field, window, cx) - place(0, field, window, cx)
        })
    }
}

#[test]
fn it_writes_moves_and_deletes() {
    let mut writer = Writer::new(LINES);
    writer.driver.type_text("one two");
    assert_eq!(writer.shown(), "one two|");
    assert_eq!(writer.after("ctrl-left"), "one |two");
    assert_eq!(writer.after("shift-left shift-left"), "on[e ]two");
    assert_eq!(writer.after("left"), "on|e two", "first to its edge");
    assert_eq!(writer.after("backspace"), "o|e two");
    assert_eq!(writer.after("enter"), "o\n|e two");
    assert_eq!(writer.after("ctrl-z ctrl-z"), "|");
    assert_eq!(writer.after("ctrl-y ctrl-y"), "o\n|e two");
    let changes = writer.heard.take();
    let changes = changes
        .iter()
        .filter(|event| **event == TextFieldEvent::Changed);
    assert_eq!(changes.count(), 13);
}

#[test]
fn it_grows_with_its_rows_and_then_scrolls() {
    let mut writer = Writer::new(LINES);
    assert_eq!(writer.height(), 40.);
    writer.set("1\n2\n3");
    assert_eq!(writer.height(), 60.);
    writer.set("1\n2\n3\n4\n5\n6\n7");
    assert_eq!(writer.height(), 100.);
    let top = |writer: &mut Writer, at: usize| {
        let place = writer.driver.find(&FIELD).expect("it is there");
        let bounds = writer.field(|field, window, cx| {
            field.bounds_for_range(at..at, Default::default(), window, cx)
        });
        f32::from(bounds.expect("a place").top() - place.top())
    };
    assert_eq!(top(&mut writer, 13), 80., "the caret is seen");
    writer.driver.press("ctrl-home");
    assert_eq!(top(&mut writer, 0), 0.);
}

#[test]
fn up_and_down_go_through_the_rows_of_a_long_line() {
    let mut writer = Writer::new(LINES);
    let fits = (px(200.) / writer.letter()) as usize;
    let text = "a".repeat(fits + 5);
    writer.set(&text);
    assert_eq!(writer.field(|field, _, _| field.row_count()), 2);
    writer.driver.press("up");
    assert_eq!(writer.field(|field, _, _| field.selection()), 5..5);
    writer.driver.press("end");
    let end = writer.field(|field, _, _| field.selection());
    assert_eq!(end, fits..fits);
    // It is at the end of the first row, so this leads to the end of the second one.
    writer.driver.press("home");
    assert_eq!(writer.field(|field, _, _| field.selection()), 0..0);
    writer.set("long line\n\nlong line");
    writer.driver.press("left up");
    writer.driver.press("up");
    assert_eq!(
        writer.shown(),
        "long lin|e\n\nlong line",
        "it remembers how far"
    );
    assert_eq!(writer.after("up"), "long lin|e\n\nlong line");
}

#[test]
fn a_mac_goes_on_to_the_edge_of_the_text() {
    let mut writer = Writer::with(LINES, Keyboard::Mac, |field| field);
    writer.set("one two");
    assert_eq!(writer.after("left up"), "|one two");
    assert_eq!(writer.after("down"), "one two|");
    assert_eq!(writer.after("alt-backspace"), "one |");
    assert_eq!(writer.after("cmd-backspace"), "|");
}

#[test]
fn it_copies_cuts_and_pastes() {
    let mut writer = Writer::new(LINES);
    writer.set("one two");
    assert_eq!(writer.after("ctrl-shift-left ctrl-x"), "one |");
    assert_eq!(writer.after("home ctrl-v ctrl-v"), "twotwo|one ");
    assert_eq!(writer.after("ctrl-z"), "two|one ");
    let item = ClipboardItem::new_string("a\r\nb".into());
    writer.field(|field, window, cx| field.paste(item.clone(), window, cx));
    assert_eq!(writer.shown(), "twoa\nb|one ");

    let mut writer = Writer::new(Kind::Line);
    writer.field(|field, window, cx| field.paste(item, window, cx));
    assert_eq!(writer.shown(), "a b|");
    writer.heard.take();
    assert_eq!(writer.after("enter"), "a b|");
    assert_eq!(writer.heard.take(), [TextFieldEvent::Return]);
}

#[test]
fn the_mouse_places_the_caret_and_selects() {
    let mut writer = Writer::new(LINES);
    let letter = writer.letter();
    writer.set("one two\nthree");
    let corner = writer.driver.find(&FIELD).expect("it is there").origin;
    let at = |letters: f32, row: f32| corner + gpui::point(letter * letters, px(ROW * (row + 0.5)));
    let click = |writer: &mut Writer, at, count, held| {
        writer.driver.update(|window, cx| {
            let press = gpui::MouseDownEvent {
                button: gpui::MouseButton::Left,
                position: at,
                modifiers: held,
                click_count: count,
                first_mouse: false,
            };
            window.dispatch_event(gpui::PlatformInput::MouseDown(press), cx);
        });
    };
    let drag = |writer: &mut Writer, to| {
        writer.driver.update(|window, cx| {
            let step = gpui::MouseMoveEvent {
                position: to,
                pressed_button: Some(gpui::MouseButton::Left),
                modifiers: Modifiers::default(),
            };
            window.dispatch_event(gpui::PlatformInput::MouseMove(step), cx);
        });
    };
    let none = Modifiers::default();
    click(&mut writer, at(2.2, 0.), 1, none);
    assert_eq!(writer.shown(), "on|e two\nthree");
    drag(&mut writer, at(2., 1.));
    assert_eq!(writer.shown(), "on[e two\nth]ree");
    click(&mut writer, at(5.5, 0.), 2, none);
    assert_eq!(writer.shown(), "one [two]\nthree");
    drag(&mut writer, at(1.5, 0.));
    assert_eq!(writer.shown(), "[one two]\nthree", "whole words");
    click(&mut writer, at(1.5, 1.), 3, none);
    assert_eq!(writer.shown(), "one two\n[three]");
    click(&mut writer, at(1., 0.), 1, none);
    click(&mut writer, at(3., 0.), 1, Modifiers::shift());
    assert_eq!(writer.shown(), "o[ne] two\nthree");
}

#[test]
fn an_input_method_writes_japanese() {
    let mut writer = Writer::with(LINES, Keyboard::Other, |field| {
        field.on_key(|_, _, _| panic!("the keys belong to the input method"))
    });
    writer.field(|field, window, cx| {
        field.set_text("😀", window, cx);
        field.replace_and_mark_text_in_range(None, "にほんご", None, window, cx);
        assert_eq!(field.marked_text_range(window, cx), Some(2..6));
        // It chooses how the first two characters are spelled.
        field.replace_and_mark_text_in_range(None, "日本語", Some(0..2), window, cx);
        let selected = field
            .selected_text_range(false, window, cx)
            .expect("a place");
        assert_eq!(selected.range, 2..4);
        assert!(field.is_composing());
    });
    writer.driver.press("escape");
    writer.field(|field, window, cx| {
        field.replace_text_in_range(None, "日本語", window, cx);
        assert_eq!((field.text(), field.is_composing()), ("😀日本語", false));
        let mut range = None;
        let text = field.text_for_range(1..3, &mut range, window, cx);
        assert_eq!((text.as_deref(), range), (Some("😀日"), Some(0..3)));
    });
}

#[test]
fn a_secret_stays_one() {
    let mut writer = Writer::new(Kind::Secret { is_revealed: false });
    writer.driver.type_text("pass word");
    let heard = writer.driver.heard(&FIELD).expect("it is heard");
    assert_eq!(heard.value.as_deref(), Some("•••••••••"));
    writer.driver.update(|_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    });
    writer.driver.press("ctrl-a ctrl-c ctrl-x");
    let copied = writer
        .driver
        .update(|_, cx| cx.read_from_clipboard()?.text());
    assert_eq!(copied.as_deref(), Some("before"));
    assert_eq!(writer.shown(), "[pass word]");
    // Going by words would tell where they are.
    assert_eq!(writer.after("end ctrl-left"), "|pass word");
    writer.field(|field, _, cx| field.set_kind(Kind::Secret { is_revealed: true }, cx));
    let heard = writer.driver.heard(&FIELD).expect("it is heard");
    assert_eq!(heard.value.as_deref(), Some("pass word"));
}

#[test]
fn the_system_only_gets_dots_for_a_secret() {
    let mut writer = Writer::new(Kind::Secret { is_revealed: false });
    // The key takes two units.
    writer.set("a🔑b");
    let mut read = |range: std::ops::Range<usize>| {
        writer.driver.update(|window, cx| {
            writer.field.update(cx, |field, cx| {
                let mut adjusted = None;
                let text = field.text_for_range(range, &mut adjusted, window, cx);
                (text.expect("it has text"), adjusted.expect("a range"))
            })
        })
    };
    assert_eq!(read(0..100), ("••••".into(), 0..4));
    assert_eq!(read(3..4), ("•".into(), 3..4));
    let (dots, given) = read(1..2);
    assert_eq!(dots.chars().count(), given.len());
    assert!(dots.chars().all(|dot| dot == '•'), "{dots}");
    let long = writer.field(|field, window, cx| field.text_length_utf16(window, cx));
    assert_eq!(long, Some(4));

    writer.field(|field, _, cx| field.set_kind(Kind::Secret { is_revealed: true }, cx));
    let text = writer.field(|field, window, cx| field.text_for_range(0..4, &mut None, window, cx));
    assert_eq!(text.as_deref(), Some("a🔑b"));
}

#[test]
fn the_owner_hears_keys_first() {
    let mut writer = Writer::with(LINES, Keyboard::Other, |field| {
        field.on_key(|key, _, _| key.key == "enter" && !key.modifiers.shift)
    });
    writer.driver.type_text("a");
    assert_eq!(writer.after("enter shift-enter"), "a\n|");
}

#[test]
fn it_can_be_locked() {
    let mut writer = Writer::with(Kind::Line, Keyboard::Other, TextField::select_all_on_focus);
    writer.set("link");
    writer.driver.update(|window, cx| window.blur(cx));
    writer.focus();
    assert_eq!(writer.shown(), "[link]");
    writer.field(|field, _, cx| field.set_disabled(true, cx));
    writer.heard.take();
    writer.driver.type_text("x");
    assert_eq!(writer.after("backspace enter"), "[link]");
    assert_eq!(writer.heard.take(), []);
}

#[test]
fn a_field_with_a_limit_takes_no_more_than_fits() {
    let mut writer = Writer::with(Kind::Line, Keyboard::Other, |field| field.at_most(5));
    writer.driver.type_text("abc");
    writer.field(|field, window, cx| field.set_text("abc", window, cx));
    writer.driver.press("end");
    // It counts as JavaScript does, where this one takes two.
    writer.driver.type_text("d\u{1f600}");
    writer.driver.type_text("e");
    writer.driver.type_text("f");
    assert_eq!(writer.field(|field, _, _| field.text().to_owned()), "abcde");
}
