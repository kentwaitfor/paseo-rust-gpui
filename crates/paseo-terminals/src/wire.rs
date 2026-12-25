//! How the types of [`paseo_screen`] are written down when they go to another process. That crate has
//! no use for it itself.

use paseo_screen::{Palette, Rgb, Saved, Size};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(remote = "Size")]
pub struct SizeForm {
    #[serde(getter = "columns")]
    columns: u16,
    #[serde(getter = "rows")]
    rows: u16,
}

fn columns(size: &Size) -> u16 {
    size.columns()
}

fn rows(size: &Size) -> u16 {
    size.rows()
}

impl From<SizeForm> for Size {
    fn from(form: SizeForm) -> Self {
        Self::new(form.columns, form.rows)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Palette")]
pub struct PaletteForm {
    #[serde(getter = "foreground")]
    foreground: [u8; 3],
    #[serde(getter = "background")]
    background: [u8; 3],
    #[serde(getter = "cursor")]
    cursor: [u8; 3],
}

fn foreground(palette: &Palette) -> [u8; 3] {
    parts(palette.foreground())
}

fn background(palette: &Palette) -> [u8; 3] {
    parts(palette.background())
}

fn cursor(palette: &Palette) -> [u8; 3] {
    parts(palette.cursor())
}

fn parts(Rgb { red, green, blue }: Rgb) -> [u8; 3] {
    [red, green, blue]
}

impl From<PaletteForm> for Palette {
    fn from(form: PaletteForm) -> Self {
        let color = |[red, green, blue]: [u8; 3]| Rgb { red, green, blue };
        Self::new(
            color(form.foreground),
            color(form.background),
            color(form.cursor),
        )
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Saved")]
pub struct SavedForm {
    #[serde(with = "SizeForm")]
    size: Size,
    history: usize,
    output: String,
    preamble: String,
}
