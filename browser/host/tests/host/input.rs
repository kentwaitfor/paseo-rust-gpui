//! The pointer, the keys and text from input methods.

use paseo_browser_link::{Button, Cursor, Held, Key, PageAsk, PageId, PageTell, Point};

use crate::program::{Picture, Program, serve};

const PAGE: &str = "<!doctype html><title>Input</title>
<style>body { margin: 0; height: 3000px; background: green } * { position: absolute; left: 0; width: 200px; height: 40px }
html, body { position: static; width: auto; height: auto } body { height: 3000px }</style>
<button style='top:0;cursor:pointer' onclick='clicks++'>Press</button>
<input style='top:50px'>
<select style='top:100px'><option>One<option>Two</select>
<input type=file style='top:150px'>
<script>
  var clicks = 0, keys = [];
  addEventListener('keydown', (event) => keys.push([event.key, event.code, event.repeat]));
</script>";

const ONE: PageId = PageId(1);
const GREEN: [u8; 3] = [0, 128, 0];

fn start() -> Program {
    let mut program = Program::start(&[]);
    program.open_fully(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    program.of(ONE, PageAsk::Focus { focused: true });
    // Chromium drops the input that comes before the first picture.
    program.see(ONE, "the page", |picture| picture.at(300, 200) == GREEN);
    program
}

pub fn click(program: &mut Program, button: Button, x: f32, y: f32) {
    let (at, held) = (Point { x, y }, Held::default());
    program.of(ONE, PageAsk::PointerMoved { at, held });
    for pressed in [true, false] {
        program.of(
            ONE,
            PageAsk::Button {
                at,
                button,
                pressed,
                clicks: 1,
                held,
            },
        );
    }
}

pub fn press(program: &mut Program, key: &str, text: Option<&str>, held: Held) {
    let key = Key::named(key);
    program.of(
        ONE,
        PageAsk::KeyDown {
            key: key.clone(),
            text: text.map(str::to_owned),
            repeated: false,
            held,
        },
    );
    program.of(ONE, PageAsk::KeyUp { key, held });
}

#[test]
fn a_click_presses_a_button() {
    let mut program = start();
    click(&mut program, Button::Left, 20., 20.);
    program.becomes(ONE, "clicks", 1);
    program.wait_of(ONE, "the hand", |tell| {
        matches!(
            tell,
            PageTell::Cursor {
                cursor: Cursor::Hand
            }
        )
        .then_some(())
    });
}

#[test]
fn the_wheel_moves_the_page() {
    let mut program = start();
    program.of(
        ONE,
        PageAsk::Wheel {
            at: Point { x: 300., y: 200. },
            by: Point { x: 0., y: -120. },
            held: Held::default(),
        },
    );
    program.becomes(ONE, "scrollY", 120);
}

#[test]
fn keys_write_and_do_what_they_should() {
    let mut program = start();
    click(&mut program, Button::Left, 20., 70.);
    program.becomes(ONE, "document.activeElement.tagName", "INPUT");
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    press(&mut program, "a", Some("a"), Held::default());
    press(&mut program, "b", Some("B"), shift);
    press(&mut program, "c", Some("c"), Held::default());
    press(&mut program, "backspace", None, Held::default());
    program.becomes(ONE, "document.activeElement.value", "aB");
    assert_eq!(
        program.run(ONE, "keys"),
        Ok(serde_json::json!([
            ["a", "KeyA", false],
            ["B", "KeyB", false],
            ["c", "KeyC", false],
            ["Backspace", "Backspace", false]
        ]))
    );
}

#[test]
fn an_input_method_changes_its_text_until_it_is_done() {
    let mut program = start();
    click(&mut program, Button::Left, 20., 70.);
    program.becomes(ONE, "document.activeElement.tagName", "INPUT");
    let value = "document.activeElement.value";
    for text in ["に", "にほ", "にほん"] {
        let end = text.encode_utf16().count() as u32;
        program.of(
            ONE,
            PageAsk::Compose {
                text: text.into(),
                selected: (end, end),
            },
        );
        program.becomes(ONE, value, text);
    }
    let letters = program.wait_of(ONE, "the places of three letters", |tell| match tell {
        PageTell::Composition { letters } if letters.len() == 3 => Some(letters.clone()),
        _ => None,
    });
    assert!(letters[0].x < letters[1].x && (50. ..90.).contains(&letters[0].y));
    program.of(
        ONE,
        PageAsk::Commit {
            text: "日本".into(),
        },
    );
    program.becomes(ONE, value, "日本");
    program.of(
        ONE,
        PageAsk::Compose {
            text: "x".into(),
            selected: (1, 1),
        },
    );
    program.becomes(ONE, value, "日本x");
    program.of(ONE, PageAsk::CancelComposition);
    program.becomes(ONE, value, "日本");
}

#[test]
fn a_list_is_part_of_the_picture() {
    let mut program = start();
    let clear = |picture: &Picture| picture.at(190, 146) == GREEN;
    program.see(ONE, "nothing below the choice", clear);
    click(&mut program, Button::Left, 20., 120.);
    program.see(ONE, "the list", |picture| !clear(picture));
    press(&mut program, "down", None, Held::default());
    press(&mut program, "enter", None, Held::default());
    program.becomes(ONE, "document.querySelector('select').value", "Two");
}

#[test]
fn a_page_goes_on_while_a_menu_or_files_are_chosen() {
    let mut program = start();
    click(&mut program, Button::Right, 300., 200.);
    click(&mut program, Button::Left, 20., 170.);
    click(&mut program, Button::Left, 20., 20.);
    program.becomes(ONE, "clicks", 1);
}

/// In a window, macOS tells Chromium what these keys do. Off screen it does not.
#[cfg(target_os = "macos")]
#[test]
fn a_mac_has_its_own_keys_for_a_text() {
    let mut program = start();
    click(&mut program, Button::Left, 20., 70.);
    let none = Held::default();
    let command = Held {
        platform: true,
        ..none
    };
    let control = Held {
        control: true,
        ..none
    };
    let option = Held { alt: true, ..none };
    let selecting = Held {
        shift: true,
        ..command
    };
    // Each begins with the cursor before the "o" of "two".
    let keys = [
        ("left", command, "one two three|0-0"),
        ("right", command, "one two three|13-13"),
        ("left", selecting, "one two three|0-6"),
        ("backspace", command, "o three|0-0"),
        ("a", control, "one two three|0-0"),
        ("e", control, "one two three|13-13"),
        ("b", control, "one two three|5-5"),
        ("f", control, "one two three|7-7"),
        ("d", control, "one tw three|6-6"),
        ("h", control, "one to three|5-5"),
        ("k", control, "one tw|6-6"),
        ("left", option, "one two three|4-4"),
        ("backspace", option, "one o three|4-4"),
    ];
    let field = "document.querySelector('input')";
    let now = format!(
        "(({{ value, selectionStart, selectionEnd }}) => `${{value}}|${{selectionStart}}-${{selectionEnd}}`)({field})"
    );
    for (key, held, then) in keys {
        let fill = format!(
            "{field}.value = 'one two three'; {field}.setSelectionRange(6, 6); keys = []; 0"
        );
        program.run(ONE, &fill).unwrap();
        press(&mut program, key, None, held);
        program.becomes(ONE, &now, then);
        // The page hears of it once.
        program.becomes(ONE, "keys.length", 1);
    }

    program
        .run(
            ONE,
            "addEventListener('keydown', (event) => event.preventDefault()); keys = []; 0",
        )
        .unwrap();
    press(&mut program, "a", None, control);
    program.becomes(ONE, "keys.join()", "a,KeyA,false");
    program.becomes(ONE, &now, "one o three|4-4");
}
