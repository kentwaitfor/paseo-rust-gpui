//! What is drawn for a screen. `clients/compare/terminal-pictures.mjs` compares the result with
//! pictures of xterm.js, and these keep it that way.

use paseo_terminal::colors::{Palette, Selection};
use paseo_terminal::drawing::{Area, CellSize, FontSize, Frame, Ink, Letters, Situation, draw};
use paseo_terminal::screen::{
    Cell, Color, Cursor, CursorShape, Rgb, Row, Screen, Style, Text, Underline, Width,
};
use paseo_terminal::size::Size;

const WHITE: Rgb = Rgb(250, 250, 250);
const BLACK: Rgb = Rgb(20, 20, 20);
const RED: Rgb = Rgb(200, 0, 0);
const BRIGHT_RED: Rgb = Rgb(255, 80, 80);
const SELECTION: Rgb = Rgb(67, 67, 67);

fn palette() -> Palette {
    let mut named = [BLACK; 16];
    named[1] = RED;
    named[9] = BRIGHT_RED;
    let selection = Selection {
        color: Rgb(255, 255, 255),
        alpha: 0.2,
        text: Some(WHITE),
    };
    Palette::new(WHITE, BLACK, RED, BLACK, selection, named)
}

fn cell(scale: f32) -> CellSize {
    // Liberation Mono.
    let font = FontSize {
        size: 13.,
        advance: 7.8,
        ascent: 10.82,
        descent: 3.9,
    };
    CellSize::of(font, scale).unwrap()
}

/// One row with this text in this style.
fn screen(text: &str, style: Style) -> Screen {
    let cells: Vec<Cell> = text
        .chars()
        .flat_map(|character| {
            let wide = character >= '\u{1100}' && !('\u{2000}'..'\u{2e00}').contains(&character);
            let cell = |text, width| Cell { text, width, style };
            match wide {
                true => vec![
                    cell(Text::One(character), Width::Wide),
                    cell(Text::Empty, Width::Rest),
                ],
                false => vec![cell(Text::One(character), Width::Narrow)],
            }
        })
        .collect();
    Screen {
        size: Size::new(1, cells.len() as u32).unwrap(),
        above: 0,
        rows: vec![Row {
            cells,
            continues: false,
        }],
        cursor: None,
    }
}

fn drawn(screen: &Screen, situation: &Situation) -> Frame {
    draw(screen, &palette(), &cell(1.), situation)
}

fn styled(style: Style) -> Frame {
    drawn(&screen("a", style), &Situation::default())
}

fn sides(area: &Area) -> (i32, i32, u32, u32) {
    (area.x, area.y, area.width, area.height)
}

#[test]
fn a_cell_has_whole_pixels() {
    let cell = |scale| {
        let cell = cell(scale);
        (cell.width, cell.height, cell.baseline)
    };
    assert_eq!(cell(1.), (7, 15, 11));
    assert_eq!(cell(2.), (15, 30, 22));
    assert_eq!(cell(1.5), (11, 23, 17));
}

#[test]
fn letters_of_one_look_are_drawn_together() {
    let frame = drawn(&screen("ab cé中d", Style::default()), &Situation::default());
    let texts: Vec<_> = frame
        .texts
        .iter()
        .map(|letters| (letters.column, letters.text.as_str(), letters.cells))
        .collect();
    let expected = [(0, "ab c", 4), (4, "é", 1), (5, "中", 2), (7, "d", 1)];
    assert_eq!(texts, expected);
    assert!(frame.backgrounds.is_empty());
}

#[test]
fn a_program_chooses_the_colors() {
    let red = Color::Palette(1);
    let text = |style| styled(style).texts[0].ink;
    let normal = Style {
        foreground: red,
        ..Style::default()
    };
    assert_eq!(text(normal).color, RED);
    let bold = Style {
        bold: true,
        ..normal
    };
    assert_eq!(text(bold).color, BRIGHT_RED);
    let dim = Style {
        dim: true,
        ..normal
    };
    assert_eq!((text(dim).color, text(dim).alpha), (RED, 0.5));

    let inverse = styled(Style {
        inverse: true,
        ..normal
    });
    assert_eq!(inverse.backgrounds[0].color.color, RED);
    assert_eq!(inverse.texts[0].ink.color, BLACK);
    let hidden = styled(Style {
        hidden: true,
        background: red,
        ..normal
    });
    assert_eq!(hidden.backgrounds.len(), 1);
    assert!(hidden.texts.is_empty());

    assert_eq!(palette().numbered(16 + 36 + 6 + 1), Rgb(95, 95, 95));
    assert_eq!(palette().numbered(255), Rgb(238, 238, 238));
}

#[test]
fn the_selection_mixes_with_a_background() {
    let situation = Situation {
        focused: true,
        selected: vec![1..3, 0..0],
        ..Situation::default()
    };
    let frame = drawn(&screen("a─b", Style::default()), &situation);
    let [area] = &frame.backgrounds[..] else {
        panic!("{:?}", frame.backgrounds)
    };
    assert_eq!((sides(area), area.color.color), ((7, 0, 14, 15), SELECTION));
    // A line is colored like a background, and not like selected text.
    assert_eq!(frame.drawn[0].ink.color, Rgb(158, 158, 158));

    let red = Style {
        background: Color::Rgb(RED),
        ..Style::default()
    };
    let frame = drawn(&screen("abc", red), &situation);
    let colors: Vec<_> = frame
        .backgrounds
        .iter()
        .map(|area| area.color.color)
        .collect();
    assert_eq!(colors, [RED, Rgb(133, 34, 34)]);
}

#[test]
fn lines_are_as_thick_as_the_font_asks() {
    let line = |underline, scale| {
        let style = Style {
            underline: Some(underline),
            ..Style::default()
        };
        let frame = draw(
            &screen("a", style),
            &palette(),
            &cell(scale),
            &Situation::default(),
        );
        frame.under_text.iter().map(sides).collect::<Vec<_>>()
    };
    assert_eq!(line(Underline::Single, 1.), [(0, 14, 7, 1)]);
    assert_eq!(line(Underline::Double, 1.), [(0, 14, 7, 1), (0, 16, 7, 1)]);
    assert_eq!(line(Underline::Dashed, 1.), [(0, 14, 4, 1), (6, 14, 1, 1)]);
    assert_eq!(
        line(Underline::Dotted, 1.),
        [(0, 14, 1, 1), (2, 14, 1, 1), (4, 14, 1, 1), (6, 14, 1, 1)]
    );
    // Below 30 pixels a line has one of them.
    assert_eq!(line(Underline::Single, 2.), [(0, 29, 15, 1)]);
    assert_eq!(line(Underline::Single, 3.), [(0, 44, 23, 2)]);

    let strike = Style {
        strikethrough: true,
        overline: true,
        ..Style::default()
    };
    let frame = styled(strike);
    assert_eq!(sides(&frame.under_text[0]), (0, 0, 7, 1));
    assert_eq!(sides(&frame.over_text[0]), (0, 6, 7, 1));
}

#[test]
fn only_letters_below_the_line_break_it() {
    let style = Style {
        underline: Some(Underline::Single),
        ..Style::default()
    };
    let frame = drawn(&screen("agb─", style), &Situation::default());
    let gaps: Vec<_> = frame
        .gaps
        .iter()
        .map(|gap| (gap.letter.text.as_str(), sides(&gap.area)))
        .collect();
    assert_eq!(gaps, [("g", (7, 13, 7, 3))]);
}

#[test]
fn the_cursor_has_a_shape_and_an_outline_without_the_focus() {
    let mut screen = screen("a中", Style::default());
    let mut cursor = |shape, column, focused, cursor_out| {
        screen.cursor = Some(Cursor {
            row: 0,
            column,
            shape,
            blinks: None,
        });
        let situation = Situation {
            focused,
            cursor_out,
            ..Situation::default()
        };
        drawn(&screen, &situation)
    };
    let areas = |frame: &Frame| frame.cursor.iter().map(sides).collect::<Vec<_>>();
    assert_eq!(areas(&cursor(None, 1, true, false)), [(7, 0, 1, 15)]);
    let line = Some(CursorShape::Underline);
    assert_eq!(areas(&cursor(line, 1, true, false)), [(7, 14, 14, 1)]);
    assert_eq!(areas(&cursor(line, 1, false, false)).len(), 4);
    assert!(areas(&cursor(line, 1, true, true)).is_empty());
    // It waits at the end of a full row.
    assert_eq!(areas(&cursor(None, 3, true, false)), [(14, 0, 1, 15)]);

    let block = cursor(Some(CursorShape::Block), 1, true, false);
    assert!(block.cursor.is_empty());
    assert_eq!(sides(&block.backgrounds[0]), (7, 0, 14, 15));
    assert_eq!(block.backgrounds[0].color.color, RED);
    assert_eq!(block.texts[1].ink.color, BLACK);
}

#[test]
fn only_symbols_that_are_much_too_wide_get_smaller() {
    let letters = |text: &str, cells| Letters {
        row: 0,
        column: 0,
        text: text.into(),
        cells,
        bold: false,
        italic: false,
        ink: Ink {
            color: Rgb(0, 0, 0),
            alpha: 1.,
        },
    };
    assert_eq!(letters("⏺", 1).has_to_fit(), Some('⏺'));
    for (text, cells) in [("a", 1), ("é", 1), ("❤", 1), ("\u{e0b0}", 1), ("中", 2)] {
        assert_eq!(letters(text, cells).has_to_fit(), None, "{text}");
    }
    let cell = CellSize {
        width: 15,
        height: 30,
        baseline: 24,
        font_size: 13.,
        scale: 2.,
    };
    assert_eq!(Letters::shrinks_to(22.6, &cell), 1.);
    assert_eq!(Letters::shrinks_to(28., &cell), 0.5);
}
