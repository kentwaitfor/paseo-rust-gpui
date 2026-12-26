//! Uses a terminal as a person would. What the mouse and the keys mean is tested in
//! `paseo-terminal`, so this is about what GPUI brings to it and what comes back.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AppContext, ClipboardItem, Context, Entity, Image, ImageFormat, Modifiers, MouseButton,
    MouseDownEvent, Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
    Window, point, px, size,
};
use paseo_terminal::colors::{Palette, Selection};
use paseo_terminal::engine::{Engine, Modes};
use paseo_terminal::keyboard::{Held, Key};
use paseo_terminal::mouse::{Encoding, Tracking};
use paseo_terminal::screen::{Cell, Cursor, Rgb, Row, Text};
use paseo_terminal::size::{Resize, Size};
use paseo_terminal_view::font::TerminalFont;
use paseo_terminal_view::view::{TerminalEvent, TerminalView};

/// Knows lines and nothing else.
struct Lines {
    rows: Vec<Row>,
    size: Size,
    modes: Modes,
}

impl Engine for Lines {
    fn write(&mut self, output: &[u8]) {
        for letter in std::str::from_utf8(output).unwrap().chars() {
            match letter {
                '\r' => {}
                '\n' => self.rows.push(Row::default()),
                // The tests switch the modes with letters that nobody writes.
                '♥' => {
                    self.modes.tracking = Tracking::Buttons;
                    self.modes.encoding = Encoding::Sgr;
                }
                '♦' => self.modes.reports_focus = true,
                _ => self.rows.last_mut().unwrap().cells.push(Cell {
                    text: Text::One(letter),
                    ..Cell::default()
                }),
            }
        }
    }

    fn resize(&mut self, size: Size) {
        self.size = size;
    }

    fn size(&self) -> Size {
        self.size
    }

    fn history(&self) -> usize {
        self.rows.len().saturating_sub(self.size.rows() as usize)
    }

    fn is_full(&self) -> bool {
        false
    }

    fn forgotten(&self) -> u64 {
        0
    }

    fn resets(&self) -> u64 {
        0
    }

    fn row(&self, row: usize) -> Option<Row> {
        self.rows.get(row).cloned()
    }

    fn link(&self, _: usize, _: usize) -> Option<String> {
        None
    }

    fn cursor(&self) -> Cursor {
        Cursor {
            row: self.rows.len() - 1 - self.history(),
            column: self.rows.last().unwrap().cells.len(),
            shape: None,
            blinks: None,
        }
    }

    fn modes(&self) -> Modes {
        self.modes
    }
}

fn terminal(window: &mut Window, cx: &mut Context<TerminalView<Lines>>) -> TerminalView<Lines> {
    let engine = Lines {
        rows: vec![Row::default()],
        size: Size::new(24, 80).unwrap(),
        modes: Modes::default(),
    };
    let font = TerminalFont::new(vec![], None, cx);
    TerminalView::new(engine, palette(), font, window, cx)
}

type Told = Rc<RefCell<Vec<TerminalEvent>>>;

fn hear(view: &Entity<TerminalView<Lines>>, cx: &mut VisualTestContext) -> Told {
    let told = Told::default();
    let heard = told.clone();
    cx.update(|_, cx| {
        cx.subscribe(view, move |_, event, _| {
            heard.borrow_mut().push(event.clone())
        })
        .detach();
    });
    told
}

fn sent(told: Vec<TerminalEvent>) -> String {
    let sent = told.into_iter().filter_map(|event| match event {
        TerminalEvent::Input(text) => Some(text),
        _ => None,
    });
    sent.collect()
}

struct Used<'a> {
    view: Entity<TerminalView<Lines>>,
    told: Told,
    cx: &'a mut VisualTestContext,
}

impl<'a> Used<'a> {
    fn open(cx: &'a mut TestAppContext, output: &str) -> Self {
        let (view, cx) = cx.add_window_view(terminal);
        let told = hear(&view, cx);
        cx.simulate_resize(size(px(200.), px(100.)));
        cx.update(|window, _| window.activate_window());
        view.update(cx, |view, cx| view.write(output.as_bytes(), cx));
        cx.run_until_parked();
        let mut used = Self { view, told, cx };
        used.wait(1000);
        used.told();
        used
    }

    fn told(&mut self) -> Vec<TerminalEvent> {
        self.cx.run_until_parked();
        self.told.take()
    }

    fn sent(&mut self) -> String {
        sent(self.told())
    }

    fn wait(&mut self, milliseconds: u64) {
        let time = Duration::from_millis(milliseconds);
        self.cx.executor().advance_clock(time);
        self.cx.run_until_parked();
    }

    /// The left edge of a cell, a little inside.
    fn cell(&mut self, row: usize, column: usize) -> Point<Pixels> {
        let scale = self.cx.update(|window, _| window.scale_factor());
        let cell = self.cx.update(|_, cx| {
            let font = TerminalFont::new(vec![], None, cx);
            font.cell(scale, cx).unwrap()
        });
        let (width, height) = cell.in_points();
        point(
            px(column as f32 * width + 1.),
            px((row as f32 + 0.5) * height),
        )
    }

    fn press(&mut self, at: Point<Pixels>, button: MouseButton) {
        self.cx
            .simulate_mouse_down(at, button, Modifiers::default());
    }

    fn release(&mut self, at: Point<Pixels>, button: MouseButton) {
        self.cx.simulate_mouse_up(at, button, Modifiers::default());
    }

    fn drag(&mut self, at: Point<Pixels>) {
        self.cx
            .simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
    }

    fn selected(&mut self) -> String {
        self.view
            .read_with(self.cx, |view, _| view.terminal().selected_text())
    }

    fn first_row(&mut self) -> usize {
        self.view
            .read_with(self.cx, |view, _| view.terminal().screen().above)
    }
}

fn palette() -> Palette {
    let (black, white) = (Rgb(0, 0, 0), Rgb(255, 255, 255));
    let selection = Selection {
        color: white,
        alpha: 0.3,
        text: None,
    };
    Palette::new(white, black, white, black, selection, [white; 16])
}

const TEXT: &str = "one two\r\nthree four\r\nfive";

fn many_lines() -> String {
    (0..50).map(|line| format!("line {line}\r\n")).collect()
}

#[gpui::test]
fn keys_and_text_go_to_the_program(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    let at = used.cell(0, 0);
    used.press(at, MouseButton::Left);
    used.release(at, MouseButton::Left);
    assert!(matches!(used.told()[..], [TerminalEvent::Pressed]));
    used.cx.simulate_input("aé");
    used.cx.simulate_keystrokes("enter up ctrl-c alt-b ctrl-_");
    assert_eq!(used.sent(), "aé\r\x1b[A\x03\x1bb\x1f");
}

#[gpui::test]
fn a_program_can_hear_about_the_focus(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, "♦");
    let at = used.cell(0, 0);
    used.press(at, MouseButton::Left);
    assert_eq!(used.sent(), "\x1b[I");
    used.cx.update(|window, cx| window.blur(cx));
    assert_eq!(used.sent(), "\x1b[O");
}

#[gpui::test]
fn rows_and_the_cursor_reach_beyond_the_text(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    let at = used.cell(0, 0);
    used.press(at, MouseButton::Left);
    let screen = used
        .view
        .read_with(used.cx, |view, _| view.terminal().screen());
    let columns = screen.size.columns() as usize;
    assert!(screen.rows.iter().all(|row| row.cells.len() == columns));
    assert_eq!(screen.cursor.map(|cursor| cursor.column), Some(4));
}

#[gpui::test]
fn held_modifiers_go_with_the_next_letter(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    let at = used.cell(0, 0);
    used.press(at, MouseButton::Left);
    used.release(at, MouseButton::Left);
    let control = Held {
        control: true,
        ..Held::default()
    };
    used.view.update(used.cx, |view, _| view.hold(control));
    used.told();
    used.cx.simulate_input("c");
    let told = used.told();
    assert!(matches!(
        &told[..],
        [TerminalEvent::HeldUsed, TerminalEvent::Input(keys)] if keys == "\x03"
    ));
    used.cx.simulate_input("c");
    assert_eq!(used.sent(), "c");

    // More text at once does not go with them, but uses them up.
    used.view.update(used.cx, |view, _| view.hold(control));
    used.cx.simulate_input("c");
    used.view.update(used.cx, |view, cx| {
        view.hold(control);
        view.paste_text("ls", cx);
        view.press_button(Key::Up, cx);
        view.hold(control);
        view.press_button(Key::Up, cx);
    });
    assert_eq!(used.sent(), "\x03ls\x1b[A\x1b[1;5A");
}

#[gpui::test]
fn an_input_method_sends_only_what_is_ready(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    used.view.update_in(used.cx, |view, window, cx| {
        use gpui::EntityInputHandler;
        view.replace_and_mark_text_in_range(None, "にほ", None, window, cx);
        assert_eq!(view.marked_text_range(window, cx), Some(0..2));
        view.replace_and_mark_text_in_range(None, "日本", None, window, cx);
    });
    assert_eq!(used.sent(), "");
    used.view.update_in(used.cx, |view, window, cx| {
        use gpui::EntityInputHandler;
        view.replace_text_in_range(None, "日本", window, cx);
        assert_eq!(view.marked_text_range(window, cx), None);
        view.unmark_text(window, cx);
    });
    assert_eq!(used.sent(), "日本");
}

/// GPUI asks for these before it lets iOS show its keyboard.
#[gpui::test]
fn the_keyboard_of_a_phone_finds_a_space_before_the_cursor(cx: &mut TestAppContext) {
    use gpui::EntityInputHandler;
    let used = Used::open(cx, TEXT);
    used.view.update_in(used.cx, |view, window, cx| {
        assert_eq!(view.text_length_utf16(window, cx), None, "elsewhere");
    });
    let window = &mut *used.cx;
    let view = window.update(|window, cx| cx.new(|cx| terminal(window, cx).with_text_for_phones()));
    let told = hear(&view, window);
    view.update_in(window, |view, window, cx| {
        assert_eq!(view.text_length_utf16(window, cx), Some(1));
        assert_eq!(
            view.text_for_range(0..1, &mut None, window, cx).as_deref(),
            Some(" ")
        );
        assert_eq!(
            view.selected_text_range(false, window, cx).unwrap().range,
            1..1
        );

        view.replace_and_mark_text_in_range(None, "にほ", None, window, cx);
        assert_eq!(view.text_length_utf16(window, cx), Some(3));
        assert_eq!(view.marked_text_range(window, cx), Some(1..3));
        assert_eq!(
            view.text_for_range(1..3, &mut None, window, cx).as_deref(),
            Some("にほ")
        );
        assert_eq!(
            view.selected_text_range(false, window, cx).unwrap().range,
            3..3
        );
        view.replace_text_in_range(None, "日本", window, cx);

        // Delete, and the key for a new line.
        view.replace_text_in_range(Some(0..1), "", window, cx);
        view.replace_text_in_range(None, "\n", window, cx);
        assert_eq!(view.text_length_utf16(window, cx), Some(1));
    });
    window.run_until_parked();
    assert_eq!(sent(told.take()), "日本\x7f\r");
}

#[gpui::test]
fn text_is_selected_and_copied(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    let (from, to) = (used.cell(0, 4), used.cell(1, 5));
    used.press(from, MouseButton::Left);
    used.drag(to);
    used.release(to, MouseButton::Left);
    assert_eq!(used.selected(), "two\nthree");
    let copy = if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    };
    used.cx.simulate_keystrokes(copy);
    assert_eq!(used.sent(), "");
    let copied = used.cx.read_from_clipboard().unwrap().text();
    assert_eq!(copied.as_deref(), Some("two\nthree"));
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn the_middle_button_pastes_what_was_selected(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    let (from, to) = (used.cell(0, 4), used.cell(0, 7));
    used.press(from, MouseButton::Left);
    used.drag(to);
    used.release(to, MouseButton::Left);
    used.press(to, MouseButton::Middle);
    assert_eq!(used.sent(), "");
    used.release(to, MouseButton::Middle);
    assert_eq!(used.sent(), "two");
    // The program gets the button if it asked for the mouse.
    used.view
        .update(used.cx, |view, cx| view.write("♥".as_bytes(), cx));
    used.press(from, MouseButton::Middle);
    used.release(from, MouseButton::Middle);
    assert_eq!(used.sent(), "\x1b[<1;5;1M\x1b[<1;5;1m");
}

#[gpui::test]
fn text_or_a_picture_is_pasted(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    used.cx
        .write_to_clipboard(ClipboardItem::new_string("a\nb".into()));
    used.view.update(used.cx, |view, cx| view.paste(cx));
    assert_eq!(used.sent(), "a\rb");
    let image = Image::from_bytes(ImageFormat::Png, vec![1]);
    used.cx.write_to_clipboard(ClipboardItem::new_image(&image));
    used.view.update(used.cx, |view, cx| view.paste(cx));
    assert!(matches!(used.told()[..], [TerminalEvent::PasteImage(_)]));
}

#[gpui::test]
fn the_wheel_scrolls(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, &many_lines());
    let (end, at) = (used.first_row(), used.cell(1, 1));
    let steps = if cfg!(target_os = "macos") { 2. } else { 6. };
    used.cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Lines(point(0., steps)),
        ..ScrollEvent::default()
    });
    assert!(used.first_row() < end);
    // Typing goes back to the end.
    used.press(at, MouseButton::Left);
    used.cx.simulate_input("a");
    assert_eq!(used.first_row(), end);
}

#[gpui::test]
fn a_selection_goes_on_while_the_mouse_waits_outside(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, &many_lines());
    let (end, at) = (used.first_row(), used.cell(1, 1));
    used.press(at, MouseButton::Left);
    used.drag(point(at.x, px(-10.)));
    assert_eq!(used.first_row(), end);
    used.wait(50);
    let next = used.first_row();
    assert!(next < end);
    used.wait(50);
    assert!(used.first_row() < next);
    used.release(at, MouseButton::Left);
    let last = used.first_row();
    used.wait(500);
    assert_eq!(used.first_row(), last);
}

#[gpui::test]
fn a_right_click_asks_for_a_menu(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    let at = used.cell(0, 1);
    used.press(at, MouseButton::Right);
    let told = used.told();
    // On a Mac, it also selects the word.
    let selects = cfg!(target_os = "macos");
    assert!(matches!(
        told[..],
        [TerminalEvent::Pressed, TerminalEvent::Menu { has_selection, .. }]
            if has_selection == selects
    ));
}

#[gpui::test]
fn a_click_on_a_link_opens_it(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, "see https://a.example/x now");
    let hover = |used: &mut Used, at| {
        used.cx.simulate_mouse_move(at, None, Modifiers::default());
        used.view
            .read_with(used.cx, |view, _| view.terminal().is_on_link())
    };
    let (before, on, end) = (used.cell(0, 1), used.cell(0, 6), used.cell(0, 15));
    assert!(!hover(&mut used, before));
    assert!(hover(&mut used, on));
    let opened = |used: &mut Used| {
        let told = used.told().into_iter().filter_map(|event| match event {
            TerminalEvent::Open(page) => Some(page),
            _ => None,
        });
        told.collect::<Vec<_>>()
    };
    used.press(on, MouseButton::Left);
    assert!(opened(&mut used).is_empty());
    used.release(on, MouseButton::Left);
    assert_eq!(opened(&mut used), ["https://a.example/x"]);
    // It has to go down and up on the link, and the right button has a menu.
    assert!(!hover(&mut used, before));
    used.press(before, MouseButton::Left);
    used.drag(end);
    used.release(end, MouseButton::Left);
    used.press(on, MouseButton::Right);
    used.release(on, MouseButton::Right);
    assert!(opened(&mut used).is_empty());
}

#[gpui::test]
fn a_path_is_a_link_once_somebody_knows_where_it_leads(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, "see src/a.rs:7 and b/c.rs");
    let (first, second) = (used.cell(0, 6), used.cell(0, 20));
    let hover = |used: &mut Used, at| {
        used.cx.simulate_mouse_move(at, None, Modifiers::default());
        used.view
            .read_with(used.cx, |view, _| view.terminal().is_on_link())
    };
    assert!(!hover(&mut used, first));
    let [TerminalEvent::LookUp(asked)] = &used.told()[..] else {
        panic!("it asks once");
    };
    assert_eq!(*asked, ["src/a.rs:7", "b/c.rs"]);
    // The answer about another line comes too late.
    let know = |used: &mut Used, asked: &[String]| {
        used.view.update(used.cx, |view, cx| {
            view.know_paths(asked, |path| path.starts_with("src"), cx);
        });
    };
    know(&mut used, &["src/a.rs:7".into()]);
    assert!(!hover(&mut used, first));
    know(&mut used, asked);
    assert!(hover(&mut used, first));
    let click = |used: &mut Used, modifiers| {
        used.cx.simulate_click(first, modifiers);
        let told = used.told().into_iter().filter_map(|event| match event {
            TerminalEvent::OpenPath { path, beside } => Some((path, beside)),
            TerminalEvent::LookUp(_) => panic!("it knows them already"),
            _ => None,
        });
        told.collect::<Vec<_>>()
    };
    let path = || "src/a.rs:7".to_owned();
    assert_eq!(click(&mut used, Modifiers::default()), [(path(), false)]);
    assert_eq!(click(&mut used, Modifiers::control()), [(path(), true)]);
    assert!(!hover(&mut used, second));
}

#[gpui::test]
fn two_clicks_select_a_word(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    let at = used.cell(1, 7);
    for clicks in 1..=2 {
        used.cx.simulate_event(MouseDownEvent {
            position: at,
            modifiers: Modifiers::default(),
            button: MouseButton::Left,
            click_count: clicks,
            first_mouse: false,
        });
        used.release(at, MouseButton::Left);
    }
    assert_eq!(used.selected(), "four");
}

#[gpui::test]
fn others_hear_about_a_size_when_it_settled(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    used.cx.simulate_resize(size(px(300.), px(200.)));
    used.cx.simulate_resize(size(px(400.), px(300.)));
    let told = used.told();
    // The owner knows how large it is at once.
    assert!(
        matches!(
            told[..],
            [TerminalEvent::Measured(one), TerminalEvent::Measured(two)] if one != two
        ),
        "{told:?}"
    );
    used.wait(100);
    let told = used.told();
    let [TerminalEvent::Resize(resize)] = told[..] else {
        panic!("{told:?}");
    };
    let size = used
        .view
        .read_with(used.cx, |view, _| view.terminal().engine().size());
    let expected = Resize {
        size,
        claims: false,
        forced: false,
    };
    assert_eq!(resize, expected);
    // Nothing changed, but now it counts.
    used.view.update(used.cx, |view, cx| view.claim_size(cx));
    used.wait(100);
    assert!(matches!(
        used.told()[..],
        [TerminalEvent::Resize(Resize {
            claims: true,
            forced: true,
            ..
        })]
    ));
}

#[gpui::test]
fn a_replay_has_its_own_size(cx: &mut TestAppContext) {
    let mut used = Used::open(cx, TEXT);
    let size = |used: &mut Used| {
        used.cx.run_until_parked();
        used.view
            .read_with(used.cx, |view, _| view.terminal().engine().size())
    };
    let own = size(&mut used);
    let other = Size::new(7, 33);
    used.view
        .update(used.cx, |view, cx| view.begin_replay(other, cx));
    assert_eq!(Some(size(&mut used)), other);
    used.view.update(used.cx, |view, cx| view.end_replay(cx));
    assert_eq!(size(&mut used), own);
}
