//! What a terminal shows, as its engine gives it and as it is drawn.

use std::ops::Range;
use std::sync::Arc;

use crate::size::Size;

/// The part of a terminal that is in view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub size: Size,
    /// How many rows there are above the first one in view.
    pub above: usize,
    /// One for each row in view.
    pub rows: Vec<Row>,
    /// `None` if a program hid it, or it is out of view. Its row counts from the first one in view.
    pub cursor: Option<Cursor>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// The line began in the row above, which was too short for it.
    pub continues: bool,
}

impl Row {
    /// What stands in these columns. Cells without a character count as spaces.
    pub fn text(&self, columns: Range<usize>) -> String {
        let mut text = String::new();
        let mut column = columns.start;
        while column < columns.end {
            match self.cells.get(column) {
                Some(cell) if cell.text != Text::Empty => {
                    cell.text.push_to(&mut text);
                    column += cell.width.cells().max(1);
                }
                _ => {
                    text.push(' ');
                    column += 1;
                }
            }
        }
        text
    }

    /// The column after the last character.
    pub(crate) fn written(&self) -> usize {
        let last = self.cells.iter().rposition(|cell| cell.text != Text::Empty);
        last.map_or(0, |last| last + self.cells[last].width.cells().max(1))
    }
}

/// One place of the grid. A wide character has two: itself, and [`Width::Rest`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cell {
    pub text: Text,
    pub width: Width,
    pub style: Style,
}

/// The character of a cell, with every mark that belongs to it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Text {
    /// Nothing was written here, or it was erased.
    #[default]
    Empty,
    One(char),
    Many(Arc<str>),
}

impl Text {
    pub fn first(&self) -> Option<char> {
        match self {
            Self::Empty => None,
            Self::One(one) => Some(*one),
            Self::Many(all) => all.chars().next(),
        }
    }

    /// How long JavaScript says that it is.
    pub(crate) fn units(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::One(one) => one.len_utf16(),
            Self::Many(all) => all.encode_utf16().count(),
        }
    }

    pub fn push_to(&self, line: &mut String) {
        match self {
            Self::Empty => {}
            Self::One(one) => line.push(*one),
            Self::Many(all) => line.push_str(all),
        }
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (None, _) => Self::Empty,
            (Some(one), None) => Self::One(one),
            _ => Self::Many(text.into()),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Width {
    #[default]
    Narrow,
    Wide,
    /// The right half of a wide character.
    Rest,
}

impl Width {
    pub fn cells(self) -> usize {
        match self {
            Self::Narrow => 1,
            Self::Wide => 2,
            Self::Rest => 0,
        }
    }
}

/// How a program wants a cell to look.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub foreground: Color,
    pub background: Color,
    pub underline: Option<Underline>,
    /// `None` if it has the color of the text.
    pub underline_color: Option<Color>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub inverse: bool,
    pub hidden: bool,
    pub strikethrough: bool,
    pub overline: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Color {
    /// That of the theme.
    #[default]
    Default,
    Palette(u8),
    Rgb(Rgb),
}

/// Red, green and blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Underline {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub row: usize,
    /// The number of columns if the next character wraps.
    pub column: usize,
    /// `None` if no program chose one.
    pub shape: Option<CursorShape>,
    /// `None` if no program chose it.
    pub blinks: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}
