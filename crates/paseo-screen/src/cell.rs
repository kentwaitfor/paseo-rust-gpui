//! One cell of a terminal.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Color {
    /// The terminal's own foreground or background.
    #[default]
    Default,
    /// One of the 16 basic colors, from the codes 30 to 47 and 90 to 107.
    Basic(u8),
    /// A color of the palette of 256, from the codes `38;5` and `48;5`. Its first 16 look like the
    /// basic ones, but xterm.js tells them apart.
    Palette(u8),
    Rgb(Rgb),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Underline {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Attributes {
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub blink: bool,
    pub inverse: bool,
    pub invisible: bool,
    pub strikethrough: bool,
    pub overline: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub foreground: Color,
    pub background: Color,
    pub underline: Option<Underline>,
    /// `Default` is the color of the text.
    pub underline_color: Color,
    pub attributes: Attributes,
}

/// What is in a cell. The text itself comes from [`Lines::push_text`](crate::Lines::push_text).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Content {
    /// Nothing was written here, or it was erased. Not the same as a space.
    Blank,
    /// Text in one column.
    Narrow,
    /// Text in two columns. The next cell is its [`Content::Rest`].
    Wide,
    /// The second column of wide text.
    Rest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cell {
    pub content: Content,
    /// A blank cell has only a background. A link has a dashed underline, whatever the program chose.
    pub style: Style,
    /// It is part of a link, whose address comes from [`Lines::link`](crate::Lines::link).
    pub linked: bool,
}
