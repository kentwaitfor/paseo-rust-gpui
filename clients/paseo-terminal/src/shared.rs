//! The engine that the clients share with the daemon.

use paseo_screen::{
    self as shared, Content, Engine as _, Lines as _, MouseEncoding, MouseTracking, Rio,
};

use crate::engine::{Engine, Modes};
use crate::mouse::{Encoding, Tracking};
use crate::screen::{Cell, Color, Cursor, CursorShape, Rgb, Row, Style, Text, Underline, Width};
use crate::size::Size;

/// Shows output without answering what programs ask in it, because the daemon does.
#[derive(Debug)]
pub struct SharedEngine {
    screen: Rio,
    most_history: usize,
}

impl SharedEngine {
    /// `history` is the most rows to keep above the screen.
    pub fn new(size: Size, history: usize) -> Self {
        Self {
            screen: Rio::new(shared_size(size), history),
            most_history: history,
        }
    }
}

impl Engine for SharedEngine {
    fn write(&mut self, output: &[u8]) {
        self.screen.write(output);
    }

    /// One column becomes two, as in the original.
    fn resize(&mut self, size: Size) {
        self.screen.resize(shared_size(size));
    }

    fn size(&self) -> Size {
        let size = self.screen.size();
        Size::new(size.rows().into(), size.columns().into()).expect("no size is zero")
    }

    fn history(&self) -> usize {
        self.screen.lines().history()
    }

    fn is_full(&self) -> bool {
        self.screen.is_alternate() || self.history() >= self.most_history
    }

    fn forgotten(&self) -> u64 {
        self.screen.lost_lines()
    }

    fn resets(&self) -> u64 {
        self.screen.resets()
    }

    fn row(&self, row: usize) -> Option<Row> {
        let lines = self.screen.lines();
        if row >= lines.count() {
            return None;
        }
        let mut text = String::new();
        let cells = (0..lines.columns()).map(|column| {
            let cell = lines.cell(row, column);
            text.clear();
            lines.push_text(row, column, &mut text);
            Cell {
                text: Text::from(text.as_str()),
                width: match cell.content {
                    Content::Blank | Content::Narrow => Width::Narrow,
                    Content::Wide => Width::Wide,
                    Content::Rest => Width::Rest,
                },
                style: style(cell.style),
            }
        });
        Some(Row {
            cells: cells.collect(),
            continues: lines.continues(row),
        })
    }

    fn link(&self, row: usize, column: usize) -> Option<String> {
        self.screen.lines().link(row, column).map(str::to_owned)
    }

    fn cursor(&self) -> Cursor {
        let cursor = self.screen.cursor();
        Cursor {
            row: cursor.row,
            column: cursor.column,
            shape: cursor.style.map(|style| match style.shape {
                shared::CursorShape::Block => CursorShape::Block,
                shared::CursorShape::Underline => CursorShape::Underline,
                shared::CursorShape::Bar => CursorShape::Bar,
            }),
            blinks: cursor.style.map(|style| style.blinking),
        }
    }

    fn modes(&self) -> Modes {
        let modes = self.screen.modes();
        Modes {
            application_cursor: modes.application_cursor_keys,
            bracketed_paste: modes.bracketed_paste,
            tracking: match modes.mouse_tracking {
                None => Tracking::Off,
                Some(MouseTracking::Presses) => Tracking::Presses,
                Some(MouseTracking::Clicks) => Tracking::Buttons,
                Some(MouseTracking::Drags) => Tracking::Drags,
                Some(MouseTracking::Everything) => Tracking::Moves,
            },
            encoding: match modes.mouse_encoding {
                MouseEncoding::Default => Encoding::Bytes,
                MouseEncoding::Sgr => Encoding::Sgr,
                MouseEncoding::SgrPixels => Encoding::SgrPixels,
            },
            reports_focus: modes.focus_events,
            hides_cursor: !self.screen.cursor().visible,
            full_screen: self.screen.is_alternate(),
            synchronized: modes.synchronized,
        }
    }
}

fn shared_size(size: Size) -> shared::Size {
    let fits = |cells: u32| u16::try_from(cells).unwrap_or(u16::MAX);
    shared::Size::new(fits(size.columns()), fits(size.rows()))
}

fn style(style: shared::Style) -> Style {
    let attributes = style.attributes;
    Style {
        foreground: color(style.foreground),
        background: color(style.background),
        underline: style.underline.map(|underline| match underline {
            shared::Underline::Single => Underline::Single,
            shared::Underline::Double => Underline::Double,
            shared::Underline::Curly => Underline::Curly,
            shared::Underline::Dotted => Underline::Dotted,
            shared::Underline::Dashed => Underline::Dashed,
        }),
        underline_color: match style.underline_color {
            shared::Color::Default => None,
            chosen => Some(color(chosen)),
        },
        bold: attributes.bold,
        dim: attributes.dim,
        italic: attributes.italic,
        inverse: attributes.inverse,
        hidden: attributes.invisible,
        strikethrough: attributes.strikethrough,
        overline: attributes.overline,
    }
}

fn color(color: shared::Color) -> Color {
    match color {
        shared::Color::Default => Color::Default,
        // They look the same.
        shared::Color::Basic(number) | shared::Color::Palette(number) => Color::Palette(number),
        shared::Color::Rgb(shared::Rgb { red, green, blue }) => Color::Rgb(Rgb(red, green, blue)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(output: &str) -> SharedEngine {
        let mut engine = SharedEngine::new(Size::new(2, 10).unwrap(), 100);
        engine.write(output.as_bytes());
        engine
    }

    fn first(output: &str) -> Cell {
        engine(output).row(0).unwrap().cells.swap_remove(0)
    }

    #[test]
    fn a_full_screen_program_leaves_what_was_there_before() {
        let text = |engine: &SharedEngine| -> Vec<String> {
            let rows = 0..engine.history() + engine.size().rows() as usize;
            let row = |at| {
                let mut line = String::new();
                for cell in engine.row(at).expect("a row").cells {
                    cell.text.push_to(&mut line);
                }
                line
            };
            rows.map(row).collect()
        };
        let mut engine = engine("one\r\ntwo\r\nthree\r\n$ ");
        let before = text(&engine);
        assert_eq!(engine.history(), 2);
        // It draws over all rows.
        engine.write(b"\x1b[?1049h\x1b[2J\x1b[Htop\r\nend");
        assert!(engine.modes().full_screen);
        let shown = text(&engine);
        let [.., top, end] = &shown[..] else {
            panic!("{shown:?}");
        };
        assert!(
            top.starts_with("top") && end.starts_with("end"),
            "{shown:?}"
        );
        engine.write(b"\x1b[?1049l");
        assert!(!engine.modes().full_screen);
        assert_eq!(text(&engine), before);
        engine.write(b"after");
        assert!(text(&engine).last().unwrap().starts_with("$ after"));
    }

    #[test]
    fn styles_stay() {
        let colors = first("\x1b[31;48;5;200;4:3;58;2;1;2;3mx").style;
        assert_eq!(colors.foreground, Color::Palette(1));
        assert_eq!(colors.background, Color::Palette(200));
        assert_eq!(colors.underline, Some(Underline::Curly));
        assert_eq!(colors.underline_color, Some(Color::Rgb(Rgb(1, 2, 3))));

        let plain = Style::default();
        for (code, style) in [
            (
                1,
                Style {
                    bold: true,
                    ..plain
                },
            ),
            (2, Style { dim: true, ..plain }),
            (
                3,
                Style {
                    italic: true,
                    ..plain
                },
            ),
            (
                4,
                Style {
                    underline: Some(Underline::Single),
                    ..plain
                },
            ),
            (
                7,
                Style {
                    inverse: true,
                    ..plain
                },
            ),
            (
                8,
                Style {
                    hidden: true,
                    ..plain
                },
            ),
            (
                9,
                Style {
                    strikethrough: true,
                    ..plain
                },
            ),
            (
                53,
                Style {
                    overline: true,
                    ..plain
                },
            ),
        ] {
            assert_eq!(first(&format!("\x1b[{code}mx")).style, style, "{code}");
        }
    }

    #[test]
    fn a_character_keeps_its_marks_and_its_width() {
        let row = engine("e\u{301}中 x").row(0).unwrap();
        let cells = row.cells.iter().map(|cell| (cell.text.clone(), cell.width));
        let expected = [
            (Text::from("e\u{301}"), Width::Narrow),
            (Text::One('中'), Width::Wide),
            (Text::Empty, Width::Rest),
            (Text::One(' '), Width::Narrow),
            (Text::One('x'), Width::Narrow),
            (Text::Empty, Width::Narrow),
        ];
        assert_eq!(cells.take(6).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn the_cursor_is_the_one_that_the_program_chose() {
        let look = |output| {
            let engine = engine(output);
            let cursor = engine.cursor();
            (cursor.shape, cursor.blinks, engine.modes().hides_cursor)
        };
        assert_eq!(look(""), (None, None, false));
        assert_eq!(look("\x1b[?25l"), (None, None, true));
        assert_eq!(
            look("\x1b[2 q"),
            (Some(CursorShape::Block), Some(false), false)
        );
        assert_eq!(
            look("\x1b[3 q"),
            (Some(CursorShape::Underline), Some(true), false)
        );
        assert_eq!(
            look("\x1b[6 q"),
            (Some(CursorShape::Bar), Some(false), false)
        );
        assert_eq!(look("\x1b[6 q\x1b[0 q"), (None, None, false));
    }

    #[test]
    fn modes_stay() {
        let modes = engine("\x1b[?1h\x1b[?2004h\x1b[?1003;1016h\x1b[?1004;1049;2026h").modes();
        let expected = Modes {
            application_cursor: true,
            bracketed_paste: true,
            tracking: Tracking::Moves,
            encoding: Encoding::SgrPixels,
            reports_focus: true,
            hides_cursor: false,
            full_screen: true,
            synchronized: true,
        };
        assert_eq!(modes, expected);
    }

    #[test]
    fn a_terminal_has_two_columns_at_least() {
        let mut engine = engine("");
        engine.resize(Size::new(1, 1).unwrap());
        assert_eq!(engine.size(), Size::new(1, 2).unwrap());
    }
}
