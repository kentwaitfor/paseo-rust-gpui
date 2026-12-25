//! The characters that a terminal draws itself, because those of a font would leave gaps between
//! the cells: lines, blocks, Braille and the arrows of prompts. Written after the
//! `CustomGlyphRasterizer` of xterm.js, whose shapes are in `drawn-characters.txt`. That file is
//! written by `clients/compare/drawn-characters.mjs`.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::OnceLock;

use crate::drawing::CellSize;

/// Shades are a pattern of pixels that goes on from cell to cell. This is where a cell is in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Phase {
    pub right: bool,
    pub down: bool,
}

impl Phase {
    /// `row` counts from the first row there is.
    fn at(row: usize, column: usize, cell: &CellSize) -> Self {
        Self {
            right: column * cell.width as usize % 2 == 1,
            down: row * cell.height as usize % 2 == 1,
        }
    }
}

/// Whether a terminal draws this character itself, and which form of it goes here.
pub fn form(character: char, row: usize, column: usize, cell: &CellSize) -> Option<Phase> {
    let parts = shapes().get(&character)?;
    Some(if parts.starts_with("S|") {
        Phase::at(row, column, cell)
    } else {
        Phase::default()
    })
}

/// The character as an SVG that fills one cell, with a unit for each pixel. Only what it covers
/// matters, not its color.
pub fn svg(character: char, phase: Phase, cell: &CellSize) -> Option<String> {
    let parts = shapes().get(&character)?;
    let (width, height) = (cell.width, cell.height);
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">"#
    );
    for (index, part) in parts.split('\t').enumerate() {
        let (part, clip) = match part.split_once("|clip ") {
            Some((part, clip)) => (part, Some(clip)),
            None => (part, None),
        };
        if let Some(clip) = clip {
            let clip = path(clip, cell, Fit::Exact);
            let _ = write!(
                svg,
                r#"<clipPath id="c{index}"><path d="{clip}"/></clipPath><g clip-path="url(#c{index})">"#
            );
        }
        draw(&mut svg, part, phase, cell);
        if clip.is_some() {
            svg.push_str("</g>");
        }
    }
    svg.push_str("</svg>");
    Some(svg)
}

/// One wave of a wavy underline as an SVG.
pub fn wave(width: u32, height: u32) -> String {
    const PARTS: [[(f32, f32); 4]; 3] = [
        [(0., 2.), (1., 3.), (2.4, 3.), (0., 0.6)],
        [(5.5, 0.), (2.5, 3.), (1.1, 3.), (4.1, 0.)],
        [(4., 0.), (6., 2.), (6., 0.6), (5.4, 0.)],
    ];
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">"#
    );
    for part in PARTS {
        svg.push_str(r#"<polygon points=""#);
        for (x, y) in part {
            let (x, y) = (x * width as f32 / 6., (3. - y) * height as f32 / 3.);
            let _ = write!(svg, "{x},{y} ");
        }
        svg.push_str(r#""/>"#);
    }
    svg.push_str("</svg>");
    svg
}

fn shapes() -> &'static HashMap<char, &'static str> {
    static SHAPES: OnceLock<HashMap<char, &'static str>> = OnceLock::new();
    SHAPES.get_or_init(|| {
        include_str!("drawn-characters.txt")
            .lines()
            .filter_map(|line| {
                let (code, parts) = line.split_once('\t')?;
                Some((char::from_u32(u32::from_str_radix(code, 16).ok()?)?, parts))
            })
            .collect()
    })
}

fn draw(svg: &mut String, part: &str, phase: Phase, cell: &CellSize) {
    let mut fields = part.split('|');
    let kind = fields.next().unwrap_or_default();
    let shape = fields.next().unwrap_or_default();
    let look = fields.next().unwrap_or_default();
    let mut padding = fields.map(|field| field.parse().unwrap_or(0.));
    let (width, height) = (cell.width as f32, cell.height as f32);
    let _ = match kind {
        // Blocks, in eighths of the cell.
        "B" => shape.split(' ').try_for_each(|block| {
            let mut sides = numbers(block);
            let mut next = |of: f32| sides.next().unwrap_or(0.) * of / 8.;
            let (x, y, wide, high) = (next(width), next(height), next(width), next(height));
            write!(
                svg,
                r#"<rect x="{x}" y="{y}" width="{wide}" height="{high}"/>"#
            )
        }),
        "S" => {
            let rows: Vec<&[u8]> = shape.split(' ').map(str::as_bytes).collect();
            svg.push_str(r#"<path d=""#);
            for y in 0..cell.height {
                let row = rows[(y as usize + usize::from(phase.down)) % rows.len()];
                for x in 0..cell.width {
                    if row[(x as usize + usize::from(phase.right)) % row.len()] == b'1' {
                        let _ = write!(svg, "M{x},{y}h1v1h-1Z");
                    }
                }
            }
            write!(svg, r#""/>"#)
        }
        "F" => {
            let path = path(shape, cell, Fit::ToPixels);
            write!(svg, r#"<path d="{path}" {}/>"#, stroke(look, cell.scale))
        }
        "P" => {
            let path = path(shape, cell, Fit::Exact);
            write!(svg, r#"<path d="{path}" {}/>"#, stroke(look, cell.scale))
        }
        // The rest of the cell is filled.
        "N" => {
            let path = path(shape, cell, Fit::Exact);
            let look = if look == "line" {
                format!(
                    r#"fill="none" stroke="black" stroke-linecap="square" stroke-width="{}""#,
                    cell.scale
                )
            } else {
                r#"fill="black""#.into()
            };
            write!(
                svg,
                r#"<mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="{width}" height="{height}"><rect width="{width}" height="{height}" fill="white"/><path d="{path}" {look}/></mask><rect width="{width}" height="{height}" mask="url(#m)"/>"#
            )
        }
        "V" => {
            // The line gets thicker with the letters, and the shape keeps away from the side.
            let line = cell.font_size / 12.;
            let mut away = || padding.next().unwrap_or(0.) * line / 2. * cell.scale;
            let fit = Fit::Between(away(), away());
            let path = path(shape, cell, fit);
            let look = if look == "line" {
                stroke("1", cell.scale * line)
            } else {
                stroke("area", 1.)
            };
            write!(svg, r#"<path d="{path}" {look}/>"#)
        }
        "D" => braille(svg, shape.parse().unwrap_or(0), width, height),
        _ => Ok(()),
    };
}

fn stroke(width: &str, scale: f32) -> String {
    match width.parse::<f32>() {
        Ok(width) => format!(
            r#"fill="none" stroke="black" stroke-miterlimit="10" stroke-width="{}""#,
            width * scale
        ),
        Err(_) => r#"fill="black""#.into(),
    }
}

fn braille(svg: &mut String, dots: u8, width: f32, height: f32) -> std::fmt::Result {
    const PLACES: [(f32, f32); 8] = [
        (1., 0.),
        (1., 2.),
        (1., 4.),
        (5., 0.),
        (5., 2.),
        (5., 4.),
        (1., 6.),
        (5., 6.),
    ];
    let (across, down) = (width / 8., height * 0.8 / 8.);
    let radius = across.min(down);
    for (bit, (x, y)) in PLACES.into_iter().enumerate() {
        if dots & (1 << bit) != 0 {
            let (x, y) = ((x + 1.) * across, height * 0.1 + (y + 1.) * down);
            write!(svg, r#"<circle cx="{x}" cy="{y}" r="{radius}"/>"#)?;
        }
    }
    Ok(())
}

/// How the points of a shape, which go from 0 to 1, get their places in a cell.
#[derive(Clone, Copy)]
enum Fit {
    Exact,
    /// In the middle of a pixel, except for 0.
    ToPixels,
    /// With this much space on the left and on the right.
    Between(f32, f32),
}

fn path(shape: &str, cell: &CellSize, fit: Fit) -> String {
    let (width, height) = (cell.width as f32, cell.height as f32);
    let place = |part: f32, across: bool| {
        let side = if across { width } else { height };
        match fit {
            Fit::ToPixels if part != 0. => (part * side).floor() + 0.5,
            Fit::Between(left, right) if across => part * (side - left - right) + left,
            Fit::Exact | Fit::ToPixels | Fit::Between(..) => part * side,
        }
    };
    // How far the two lines of a double line are from the middle.
    let gap = (0.15, 0.15 / height * width);
    let mut path = String::new();
    for step in shape.split(' ') {
        let Some(kind) = step.get(..1) else { continue };
        path.push_str(kind);
        for (at, number) in step[1..]
            .split(',')
            .filter(|one| !one.is_empty())
            .enumerate()
        {
            let mut terms = number.split(':').map(|term| term.parse().unwrap_or(0.));
            let mut next = || terms.next().unwrap_or(0.);
            let part = next() + next() * gap.0 + next() * gap.1;
            let number = match (kind, at) {
                // An arc has its radii first, then an angle and two switches.
                ("A", 0) => part * width,
                ("A", 1) => part * height,
                ("A", 2..=4) => part,
                ("A", 5) | ("H", _) => place(part, true),
                ("A", _) | ("V", _) => place(part, false),
                _ => place(part, at % 2 == 0),
            };
            let _ = write!(path, "{}{number}", if at == 0 { "" } else { "," });
        }
    }
    path
}

fn numbers(list: &str) -> impl Iterator<Item = f32> {
    list.split(',').map(|number| number.parse().unwrap_or(0.))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: CellSize = CellSize {
        width: 8,
        height: 17,
        baseline: 13,
        font_size: 13.,
        scale: 1.,
    };

    #[test]
    fn lines_meet_in_the_middle_of_a_pixel() {
        let svg = svg('─', Phase::default(), &CELL).unwrap();
        assert!(svg.contains(r#"d="M0,8.5L8.5,8.5""#), "{svg}");
        assert!(svg.contains(r#"stroke-width="1""#), "{svg}");
    }

    #[test]
    fn shades_go_on_in_the_next_cell() {
        let odd = CellSize { width: 7, ..CELL };
        assert_eq!(form('▒', 0, 1, &CELL), Some(Phase::default()));
        let next = Phase {
            right: true,
            down: true,
        };
        assert_eq!(form('▒', 1, 1, &odd), Some(next));
        assert_eq!(form('█', 1, 1, &odd), Some(Phase::default()));
        assert_eq!(form('a', 0, 0, &odd), None);
    }

    #[test]
    fn every_shape_can_be_drawn() {
        assert_eq!(shapes().len(), 778);
        for character in shapes().keys() {
            let svg = svg(*character, Phase::default(), &CELL).unwrap();
            assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");
            assert!(
                svg.contains(" d=")
                    || svg.contains("<rect")
                    || svg.contains("<circle")
                    || *character == '\u{2800}'
            );
        }
    }
}
