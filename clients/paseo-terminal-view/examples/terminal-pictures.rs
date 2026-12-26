//! Draws the screens that `clients/compare/terminal-pictures.mjs` wrote down, without a window.
//!
//!   cargo run -p paseo-terminal-view --example terminal-pictures -- <folder>

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Context, HeadlessAppContext, IntoElement, Pixels, Render, Rgba, SharedString, Size,
    Window, div, px, size,
};
use paseo_terminal::colors::{Palette, Selection};
use paseo_terminal::drawing::{Situation, draw};
use paseo_terminal::keyboard::System;
use paseo_terminal::screen::{Rgb, Screen};
use paseo_terminal::shared::SharedEngine;
use paseo_terminal::terminal::Terminal;
use paseo_terminal_view::font::TerminalFont;
use paseo_terminal_view::picture::{Shapes, picture};
use serde_json::Value;

struct Picture(Value);

impl Render for Picture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = &self.0;
        let palette = palette(&page["colors"]);
        let font = TerminalFont::new(families(page, cx), number(&page["fontSize"]), cx);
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

/// Those of the page's list that this device has.
fn families(page: &Value, cx: &App) -> Vec<SharedString> {
    let installed = cx.text_system().all_font_names();
    let list = page["font"].as_str().unwrap_or_default().split(',');
    let names = list.map(|name| name.trim().trim_matches(['"', '\'']).to_owned());
    names
        .filter(|name| installed.contains(name))
        .map(SharedString::from)
        .collect()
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

/// What the terminal has in view after this output.
fn screen(page: &Value) -> Screen {
    let count = |name: &str| page[name].as_u64().unwrap() as u32;
    let size = paseo_terminal::size::Size::new(count("rows"), count("cols")).unwrap();
    let mut terminal = Terminal::new(SharedEngine::new(size, 0), System::Other, (1., 1.));
    terminal.write(page["text"].as_str().unwrap().as_bytes(), Duration::ZERO);
    // It has no cursor before the first time.
    terminal.focus(true, Duration::ZERO);
    terminal.screen()
}

/// The columns in each row that belong to a part of the text.
fn part(page: &Value, name: &str) -> Vec<Range<usize>> {
    let Some(part) = page[name].as_array() else {
        return vec![];
    };
    let [columns, rows] = ["cols", "rows"].map(|side| page[side].as_u64().unwrap() as usize);
    let [column, row, length] = [0, 1, 2].map(|at| part[at].as_u64().unwrap() as usize);
    let (start, end) = (row * columns + column, row * columns + column + length);
    let of_row = |row| {
        let first = row * columns;
        let from = start.clamp(first, first + columns) - first;
        from..(end.clamp(first, first + columns) - first).max(from)
    };
    (0..rows).map(of_row).collect()
}

fn situation(page: &Value) -> Situation {
    Situation {
        focused: page["focused"].as_bool().unwrap(),
        cursor_out: false,
        selected: part(page, "selection"),
        link: part(page, "link"),
    }
}
