/// How many cells a terminal has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    columns: u16,
    rows: u16,
}

impl Size {
    /// The smallest terminal of xterm.js has two columns and one row, and it raises anything
    /// smaller to that.
    pub const fn new(columns: u16, rows: u16) -> Self {
        Self {
            columns: if columns < 2 { 2 } else { columns },
            rows: if rows < 1 { 1 } else { rows },
        }
    }

    pub const fn columns(self) -> u16 {
        self.columns
    }

    pub const fn rows(self) -> u16 {
        self.rows
    }
}
