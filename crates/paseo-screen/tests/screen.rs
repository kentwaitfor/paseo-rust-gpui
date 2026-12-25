//! What Paseo adds to its terminal, from the public interface.

use paseo_screen::{
    Attributes, Changes, Color, Content, CursorShape, CursorStyle, Engine, Event, Lines,
    MouseEncoding, MouseTracking, Palette, Rgb, Rio, Screen, Size, Underline, line_text,
    output_lines,
};

fn screen(columns: u16, rows: u16) -> Screen<Rio> {
    Screen::new(Size::new(columns, rows), 100, Palette::default())
}

fn reply(text: &str) -> Event {
    Event::Reply(text.into())
}

#[test]
fn it_answers_what_paseo_answers() {
    for (question, answer) in [
        ("\x1b[c", Some("\x1b[?62;4;22c")),
        ("\x1b[0c", Some("\x1b[?62;4;22c")),
        ("\x1b[>c", None),
        ("\x1b[5n", Some("\x1b[0n")),
        ("ab\x1b[6n", Some("\x1b[1;3R")),
        ("ab\x1b[?6n", Some("\x1b[?1;3R")),
        ("\x1b[?996n", Some("\x1b[?997;1n")),
        ("\x1b[?2031$p", Some("\x1b[?2031;2$y")),
        ("\x1b[?2031h\x1b[?2031$p", Some("\x1b[?2031;1$y")),
        ("\x1b[?2031h\x1bc\x1b[?2031$p", Some("\x1b[?2031;2$y")),
        ("\x1b[?25$p", None),
        ("\x1b]10;?\x07", Some("\x1b]10;rgb:e6e6/e6e6/e6e6\x1b\\")),
        ("\x1b]11;?\x1b\\", Some("\x1b]11;rgb:0b0b/0b0b/0b0b\x1b\\")),
        ("\x1b]12;?\x07", Some("\x1b]12;rgb:e6e6/e6e6/e6e6\x1b\\")),
        ("\x1b]4;1;?\x07", None),
        ("\x1b[>q", None),
        ("\x1b[18t", None),
        ("\x1b[=5u\x1b[?u", Some("\x1b[?5u")),
    ] {
        let expected: Vec<_> = answer.map(reply).into_iter().collect();
        assert_eq!(
            screen(10, 3).write(question.as_bytes()),
            expected,
            "{question:?}"
        );
    }
}

#[test]
fn a_full_row_puts_the_cursor_past_its_end() {
    let mut screen = screen(4, 2);
    assert_eq!(screen.write(b"abcd\x1b[6n"), [reply("\x1b[1;5R")]);
    assert_eq!(screen.engine().cursor().column, 4);
}

#[test]
fn it_tells_about_titles_and_commands() {
    let output = b"\x1b]0;one\x07\x1b]2;two\x1b\\\x1b]1;icon\x07\
        \x1b]633;D\x07\x1b]633;D;-1\x07\x1b]633;D;130\x07\
        \x1b]633;A\x07\x1b]633;D;x\x07\x1b]633;D;1;2\x07\x1b]633;D;+1\x07\x1b]633;Done\x07";
    assert_eq!(
        screen(10, 3).write(output),
        [
            Event::Title("one".into()),
            Event::Title("two".into()),
            Event::CommandFinished(None),
            Event::CommandFinished(Some(-1)),
            Event::CommandFinished(Some(130)),
        ]
    );
}

#[test]
fn programs_hear_about_the_color_scheme_if_they_asked() {
    let light = Palette::from_hex(None, Some("#ffffff"), None);
    let mut screen = screen(10, 3);
    assert_eq!(screen.set_palette(light), None);
    screen.write(b"\x1b[?2031h");
    assert_eq!(screen.set_palette(light), None, "nothing changed");
    let dark = Palette::default();
    assert_eq!(screen.set_palette(dark).as_deref(), Some("\x1b[?997;1n"));
    assert_eq!(screen.set_palette(light).as_deref(), Some("\x1b[?997;2n"));
}

#[test]
fn a_save_has_what_xterm_leaves_out() {
    let mut screen = screen(10, 3);
    screen.write(b"\x1b[?1h\x1b[?1002h\x1b[?1006h\x1b[?25l\x1b[3 qab");
    let saved = screen.save(None);
    assert_eq!(
        saved.output,
        "ab\x1b[?1h\x1b[?1002h\x1b[1;3H\x1b[?1006h\x1b[?25l\x1b[3 q"
    );
    assert_eq!(saved.preamble, "\x1b[?1h");
    assert_eq!((saved.size, saved.history), (Size::new(10, 3), 0));
}

#[test]
fn a_save_can_have_less_of_the_history() {
    let mut screen = screen(10, 2);
    screen.write(b"1\r\n2\r\n3\r\n4\r\n5\x1b[?1049hfull");
    let saved = screen.save(Some(1));
    assert_eq!(
        saved.output,
        "3\r\n4\r\n5\x1b[?1049h\x1b[H\r\n\x1b[1Cfull\x1b[2;6H\x1b[?25h"
    );
    assert_eq!(saved.history, 3);
    assert!(screen.engine().is_alternate());
    assert_eq!(output_lines(&screen.engine().lines()), [" full"]);
}

#[test]
fn a_cell_has_its_text_and_style() {
    let mut screen = screen(20, 2);
    screen.write(
        "\x1b[1;4:3;53;31;48;2;1;2;3;58;5;9mA\x1b[0;38;5;1m日e\u{301}\x1b[44m\x1b[K".as_bytes(),
    );
    let lines = screen.engine().lines();
    let text = |column| {
        let mut text = String::new();
        lines.push_text(0, column, &mut text);
        text
    };
    let cell = lines.cell(0, 0);
    assert_eq!((cell.content, text(0)), (Content::Narrow, "A".into()));
    let style = cell.style;
    assert_eq!(style.foreground, Color::Basic(1));
    let (red, green, blue) = (1, 2, 3);
    assert_eq!(style.background, Color::Rgb(Rgb { red, green, blue }));
    assert_eq!(style.underline, Some(Underline::Curly));
    assert_eq!(style.underline_color, Color::Palette(9));
    let expected = Attributes {
        bold: true,
        overline: true,
        ..Attributes::default()
    };
    assert_eq!(style.attributes, expected);

    assert_eq!(lines.cell(0, 1).style.foreground, Color::Palette(1));
    assert_eq!(
        (lines.cell(0, 1).content, text(1)),
        (Content::Wide, "日".into())
    );
    assert_eq!(
        (lines.cell(0, 2).content, text(2)),
        (Content::Rest, String::new())
    );
    assert_eq!(
        (lines.cell(0, 3).content, text(3)),
        (Content::Narrow, "e\u{301}".into())
    );
    let blank = lines.cell(0, 9);
    assert_eq!((blank.content, text(9)), (Content::Blank, String::new()));
    assert_eq!(blank.style.background, Color::Basic(4));
    assert_eq!(blank.style.foreground, Color::Default);
}

#[test]
fn a_link_has_its_address_and_an_underline() {
    let mut screen = screen(20, 2);
    screen.write(b"\x1b]8;;https://example.com/a\x07here\x1b]8;;\x07 not");
    let lines = screen.engine().lines();
    assert_eq!(lines.link(0, 3), Some("https://example.com/a"));
    assert_eq!(lines.cell(0, 3).style.underline, Some(Underline::Dashed));
    assert!(lines.cell(0, 3).linked && !lines.cell(0, 5).linked);
    assert_eq!(lines.link(0, 5), None);
}

#[test]
fn it_knows_the_modes_and_the_cursor() {
    let mut screen = screen(10, 3);
    let modes = screen.engine().modes();
    assert!(modes.wraparound && !modes.bracketed_paste);
    assert_eq!(modes.mouse_tracking, None);
    assert_eq!(screen.engine().cursor().style, None);

    screen.write(b"\x1b[?2004;1003;1016h\x1b[?1000h\x1b[?25l\x1b[6 q");
    let modes = screen.engine().modes();
    assert!(modes.bracketed_paste && screen.input_modes().bracketed_paste);
    assert_eq!(modes.mouse_tracking, Some(MouseTracking::Clicks));
    assert_eq!(modes.mouse_encoding, MouseEncoding::SgrPixels);
    let cursor = screen.engine().cursor();
    assert!(!cursor.visible);
    let (shape, blinking) = (CursorShape::Bar, false);
    assert_eq!(cursor.style, Some(CursorStyle { shape, blinking }));
}

#[test]
fn a_reader_hears_which_rows_changed() {
    let mut screen = screen(10, 3);
    let mut changes = Changes::default();
    let mut changed = |screen: &Screen<Rio>, back: usize| {
        let lines = screen.engine().lines();
        changes.since_last(&lines, lines.history() - back)
    };
    assert_eq!(changed(&screen, 0), [0, 1, 2]);
    assert_eq!(changed(&screen, 0), [0; 0]);
    screen.write(b"a\r\n\x1b[31mb");
    assert_eq!(changed(&screen, 0), [0, 1]);
    screen.write(b"\rb");
    assert_eq!(changed(&screen, 0), [0; 0], "the same again");
    screen.write(b"\r\n\n");
    assert_eq!(changed(&screen, 0), [0, 1]);
    assert_eq!(changed(&screen, 1), [0, 1]);
}

#[test]
fn a_size_is_never_too_small() {
    let mut screen = screen(10, 3);
    screen.write(b"abc");
    screen.resize(Size::new(0, 0));
    assert_eq!(screen.engine().size(), Size::new(2, 1));
    screen.write("日本\r\n\x1b[5Bx".as_bytes());
    screen.resize(Size::new(300, 100));
    assert_eq!(screen.engine().size(), Size::new(300, 100));
}

/// rio-vt alone loses the letter after a character that was cut.
#[test]
fn nothing_is_lost_where_the_output_is_cut() {
    let mut whole = screen(20, 2);
    whole.write("éaéb".as_bytes());
    let mut cut = screen(20, 2);
    cut.write(&"éaéb".as_bytes()[..1]);
    cut.write(&"éaéb".as_bytes()[1..]);
    assert_eq!(cut.save(None).output, whole.save(None).output);
}

#[test]
fn it_counts_the_lines_that_are_lost() {
    let mut screen = Screen::<Rio>::new(Size::new(8, 3), 2, Palette::default());
    let mut lost = |output: &str| {
        screen.write(output.as_bytes());
        (screen.engine().lost_lines(), screen.engine().resets())
    };
    assert_eq!(lost("1\r\n2\r\n3\r\n4\r\n5"), (0, 0));
    assert_eq!(lost("\r\n6\r\n7"), (2, 0), "the history is full");
    assert_eq!(
        lost("\x1b[1;2r\x1b[2H\n\x1b[r"),
        (3, 0),
        "margins at the top"
    );
    assert_eq!(
        lost("\x1b[2;3r\x1b[3H\n\x1b[r\x1b[3H"),
        (3, 0),
        "margins below"
    );
    assert_eq!(lost("\x1b[?1049h"), (3, 0));
    assert_eq!(lost("\n\n"), (5, 0), "the alternate screen has no history");
    assert_eq!(lost("\x1b[?1049l\x1b[3J"), (7, 0));
    assert_eq!(lost("1\r\n2\r\n3\x1bc"), (7, 1));
}

#[test]
fn lines_without_a_place_come_out_at_the_end() {
    // The original did this. Its last line was `q`.
    let mut screen = Screen::<Rio>::new(Size::new(8, 2), 3, Palette::default());
    screen.write(b"a\r\nb\r\nc\r\nabcdefghijklmnop\r\nxyz\r\nabc123\r\nq");
    screen.resize(Size::new(5, 2));
    let lines = screen.engine().lines();
    let texts: Vec<_> = (0..lines.count())
        .map(|line| (lines.continues(line), line_text(&lines, line)))
        .collect();
    let expected = [
        (true, "p"),
        (false, "xyz"),
        (false, "abc12"),
        (true, "3"),
        (true, "klmno"),
    ];
    assert_eq!(texts, expected.map(|(on, text)| (on, text.to_owned())));
}

#[test]
fn programs_can_hold_the_picture_back() {
    let mut screen = screen(10, 3);
    let mut holds = |output: &[u8]| {
        screen.write(output);
        screen.engine().modes().synchronized
    };
    assert!(!holds(b"a"));
    assert!(holds(b"\x1b[?2026hb"));
    assert!(!holds(b"c\x1b[?2026l"));
    assert!(!holds(b"\x1b[?2026h\x1bc"));
}
