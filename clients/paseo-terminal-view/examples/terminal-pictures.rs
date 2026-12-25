//! Draws the screens that `clients/compare/terminal-pictures.mjs` wrote down, without a window.
//!
//!   cargo run -p paseo-terminal-view --example terminal-pictures -- <folder>

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    Context, HeadlessAppContext, IntoElement, Pixels, Render, Rgba, Size, Window, div, px, size,
};
use paseo_terminal::colors::{Palette, Selection};
use paseo_terminal::drawing::{Situation, draw};
use paseo_terminal::screen::{
    Cell, Color, Cursor, CursorShape, Rgb, Row, Screen, Style, Underline, Width,
};
use paseo_terminal_view::font::TerminalFont;
use paseo_terminal_view::picture::{Shapes, picture};
use serde_json::Value;

struct Picture(Value);

impl Render for Picture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = &self.0;
        let palette = palette(&page["colors"]);
        let font = TerminalFont::new(page["font"].as_str(), number(&page["fontSize"]), cx);
        let cell = font.cell(number(&page["scale"]).unwrap(), cx).unwrap();
        let sides = [cell.width, cell.height].map(u64::from);
        let theirs = [0, 1].map(|at| page["cell"][at].as_u64().unwrap());
        if sides != theirs {
            println!("{}: a cell is {sides:?}, not {theirs:?}", page["name"]);
        }
        let screen = screen(page);
        let frame = draw(&screen, &palette, &cell, &situation(page));
        let Rgb(r, g, b) = palette.background;
        let [r, g, b] = [r, g, b].map(|channel| f32::from(channel) / 255.);
        div().size_full().bg(Rgba { r, g, b, a: 1. }).child(picture(
            frame,
            cell,
            font,
            Shapes::default(),
        ))
    }
}

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    let pages = std::fs::read_to_string(folder.join("screens.json")).expect("the screens");
    let pages: Vec<Value> = serde_json::from_str(&pages).expect("JSON");
    for page in pages {
        let file = folder.join(format!("{}-ours.png", page["name"].as_str().unwrap()));
        let [width, height] = ["width", "height"].map(|side| px(number(&page[side]).unwrap()));
        let scale = number(&page["scale"]).unwrap();
        save(&file, size(width, height), scale, Picture(page));
    }
}

/// Without a window, and with this many pixels to a point.
fn save(file: &Path, size: Size<Pixels>, scale: f32, view: Picture) {
    let fonts = gpui_platform::current_platform(true).text_system();
    let renderer = gpui_platform::current_headless_renderer;
    let mut app = HeadlessAppContext::with_platform(fonts, Arc::new(()), renderer);
    let window = app
        .open_window(size, |_, cx| cx.new(|_| view))
        .expect("a window that is never shown");
    app.simulate_window_scale_factor_change(window.into(), scale);
    app.run_until_parked();
    let image = app
        .capture_screenshot(window.into())
        .expect("a machine that can draw");
    image.save(file).expect("a place for the picture");
}

fn number(value: &Value) -> Option<f32> {
    value.as_f64().map(|value| value as f32)
}

fn hex(text: &str) -> Rgb {
    let value = u32::from_str_radix(&text[1..7], 16).unwrap();
    let [_, r, g, b] = value.to_be_bytes();
    Rgb(r, g, b)
}

fn palette(colors: &Value) -> Palette {
    let color = |name: &str| hex(colors[name].as_str().unwrap());
    let names = [
        "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    ];
    let named = std::array::from_fn(|at| {
        let name = names[at % 8];
        if at < 8 {
            return color(name);
        }
        color(&format!("bright{}{}", name[..1].to_uppercase(), &name[1..]))
    });
    let selection = colors["selectionBackground"].as_str().unwrap();
    let (selection, alpha) = match selection.strip_prefix("rgba(") {
        Some(parts) => {
            let parts: Vec<f32> = parts
                .trim_end_matches(')')
                .split(',')
                .map(|part| part.trim().parse().unwrap())
                .collect();
            let [r, g, b] = [0, 1, 2].map(|at| parts[at] as u8);
            (Rgb(r, g, b), parts[3])
        }
        None => (hex(selection), 1.),
    };
    let selection = Selection {
        color: selection,
        alpha,
        text: colors["selectionForeground"].as_str().map(hex),
    };
    Palette::new(
        color("foreground"),
        color("background"),
        color("cursor"),
        color("cursorAccent"),
        selection,
        named,
    )
}

fn color(value: &Value) -> Option<Color> {
    if let Some(number) = value["palette"].as_u64() {
        return Some(Color::Palette(number as u8));
    }
    let [_, r, g, b] = (value["rgb"].as_u64()? as u32).to_be_bytes();
    Some(Color::Rgb(Rgb(r, g, b)))
}

fn screen(page: &Value) -> Screen {
    let count = |name: &str| page[name].as_u64().unwrap() as u32;
    let rows = page["lines"].as_array().unwrap().iter();
    let cursor = &page["cursor"];
    Screen {
        size: paseo_terminal::size::Size::new(count("rows"), count("cols")).unwrap(),
        above: 0,
        rows: rows
            .map(|cells| Row {
                cells: cells.as_array().unwrap().iter().map(cell).collect(),
                continues: false,
            })
            .collect(),
        cursor: cursor["x"].as_u64().map(|column| Cursor {
            column: column as usize,
            row: cursor["y"].as_u64().unwrap() as usize,
            shape: cursor["shape"].as_str().map(|shape| match shape {
                "block" => CursorShape::Block,
                "underline" => CursorShape::Underline,
                _ => CursorShape::Bar,
            }),
            blinks: None,
        }),
    }
}

fn cell(cell: &Value) -> Cell {
    let is = |name: &str| {
        cell["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == name)
    };
    Cell {
        text: cell["text"].as_str().unwrap().into(),
        width: match cell["width"].as_u64() {
            Some(0) => Width::Rest,
            Some(2) => Width::Wide,
            _ => Width::Narrow,
        },
        style: Style {
            foreground: color(&cell["fg"]).unwrap_or_default(),
            background: color(&cell["bg"]).unwrap_or_default(),
            underline: match cell["line"].as_u64() {
                Some(1) => Some(Underline::Single),
                Some(2) => Some(Underline::Double),
                Some(3) => Some(Underline::Curly),
                Some(4) => Some(Underline::Dotted),
                Some(5) => Some(Underline::Dashed),
                _ => None,
            },
            underline_color: color(&cell["lineColor"]),
            bold: is("Bold"),
            dim: is("Dim"),
            italic: is("Italic"),
            inverse: is("Inverse"),
            hidden: is("Invisible"),
            strikethrough: is("Strikethrough"),
            overline: is("Overline"),
        },
    }
}

fn situation(page: &Value) -> Situation {
    let columns = page["cols"].as_u64().unwrap() as usize;
    let mut selected = vec![];
    if let Some(selection) = page["selection"].as_array() {
        let [column, row, length] = [0, 1, 2].map(|at| selection[at].as_u64().unwrap() as usize);
        let (start, end) = (row * columns + column, row * columns + column + length);
        for row in 0..page["rows"].as_u64().unwrap() as usize {
            let first = row * columns;
            let from = start.clamp(first, first + columns) - first;
            selected.push(from..(end.clamp(first, first + columns) - first).max(from));
        }
    }
    Situation {
        focused: page["focused"].as_bool().unwrap(),
        cursor_out: false,
        selected,
    }
}
