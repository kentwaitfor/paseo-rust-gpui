//! Paints what `paseo-terminal` decided to draw.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, Bounds, ContentMask, FontId, Hsla, IntoElement, Pixels, Point, Rgba, SharedString, Size,
    Styled, TextRun, TransformationMatrix, Window, canvas, fill, point, px, size,
};
use paseo_terminal::drawing::{Area, CellSize, Drawn, Frame, Gap, Ink, Letters};
use paseo_terminal::drawn::{self, Phase};
use paseo_terminal::screen::Rgb;

use crate::font::TerminalFont;

/// Keeps the shapes of characters between two pictures. One belongs to one terminal.
#[derive(Clone, Default)]
pub struct Shapes(Rc<RefCell<HashMap<(char, Phase), Shape>>>);

/// The name by which GPUI keeps it, and its SVG.
#[derive(Clone)]
struct Shape(SharedString, SharedString);

impl Shapes {
    /// To be called when the size of the cells changes.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    fn get(&self, character: char, phase: Phase, cell: &CellSize) -> Option<Shape> {
        let mut shapes = self.0.borrow_mut();
        if let Some(shape) = shapes.get(&(character, phase)) {
            return Some(shape.clone());
        }
        let shape = Shape(
            format!("terminal/{character}/{phase:?}/{cell:?}").into(),
            drawn::svg(character, phase, cell)?.into(),
        );
        shapes.insert((character, phase), shape.clone());
        Some(shape)
    }
}

/// An element with this frame in its top left corner. The background is not in it.
pub fn picture(
    frame: Frame,
    cell: CellSize,
    font: TerminalFont,
    shapes: Shapes,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let painter = Painter {
                // A cell begins at a pixel.
                origin: bounds
                    .origin
                    .map(|side| px((f32::from(side) * cell.scale).round() / cell.scale)),
                cell: &cell,
                font: &font,
                shapes: &shapes,
            };
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                painter.paint(&frame, window, cx);
            });
        },
    )
    .size_full()
}

pub(crate) struct Painter<'a> {
    pub origin: Point<Pixels>,
    pub cell: &'a CellSize,
    pub font: &'a TerminalFont,
    pub shapes: &'a Shapes,
}

impl Painter<'_> {
    pub fn paint(&self, frame: &Frame, window: &mut Window, cx: &mut App) {
        self.areas(&frame.backgrounds, window);
        self.areas(&frame.under_text, window);
        for wave in &frame.waves {
            self.wave(wave, window, cx);
        }
        for gap in &frame.gaps {
            self.gap(gap, window);
        }
        for letters in &frame.texts {
            self.letters(letters, Point::default(), window);
        }
        for drawn in &frame.drawn {
            self.drawn(drawn, window, cx);
        }
        self.areas(&frame.over_text, window);
        self.areas(&frame.cursor, window);
        self.areas(&frame.link, window);
    }

    fn points(&self, pixels: f32) -> Pixels {
        px(pixels / self.cell.scale)
    }

    fn at(&self, x: i32, y: i32) -> Point<Pixels> {
        self.origin + point(self.points(x as f32), self.points(y as f32))
    }

    fn bounds(&self, area: &Area) -> Bounds<Pixels> {
        Bounds {
            origin: self.at(area.x, area.y),
            size: self.size(area.width, area.height),
        }
    }

    fn size(&self, width: u32, height: u32) -> Size<Pixels> {
        size(self.points(width as f32), self.points(height as f32))
    }

    fn cell(&self, row: usize, column: usize) -> Point<Pixels> {
        self.at(
            (column * self.cell.width as usize) as i32,
            (row * self.cell.height as usize) as i32,
        )
    }

    fn areas(&self, areas: &[Area], window: &mut Window) {
        for area in areas {
            window.paint_quad(fill(self.bounds(area), color(area.color)));
        }
    }

    fn wave(&self, area: &Area, window: &mut Window, cx: &App) {
        let name = format!("terminal/wave/{}/{}", area.width, area.height);
        let svg = drawn::wave(area.width, area.height);
        self.svg(
            self.bounds(area),
            Shape(name.into(), svg.into()),
            area.color,
            window,
            cx,
        );
    }

    fn drawn(&self, drawn: &Drawn, window: &mut Window, cx: &App) {
        let Some(shape) = self.shapes.get(drawn.character, drawn.phase, self.cell) else {
            return;
        };
        let bounds = Bounds {
            origin: self.cell(drawn.row, drawn.column),
            size: self.size(self.cell.width, self.cell.height),
        };
        self.svg(bounds, shape, drawn.ink, window, cx);
    }

    fn svg(&self, bounds: Bounds<Pixels>, shape: Shape, ink: Ink, window: &mut Window, cx: &App) {
        let Shape(name, svg) = shape;
        let unmoved = TransformationMatrix::unit();
        // A character that can't be drawn is left out, as in xterm.js.
        let _ = window.paint_svg(bounds, name, Some(svg.as_bytes()), unmoved, color(ink), cx);
    }

    /// GPUI can't draw around a letter, so it is drawn once in each direction.
    fn gap(&self, gap: &Gap, window: &mut Window) {
        const DIAGONAL: f32 = std::f32::consts::FRAC_1_SQRT_2;
        let around = [
            (1., 0.),
            (DIAGONAL, DIAGONAL),
            (0., 1.),
            (-DIAGONAL, DIAGONAL),
            (-1., 0.),
            (-DIAGONAL, -DIAGONAL),
            (0., -1.),
            (DIAGONAL, -DIAGONAL),
        ];
        let bounds = self.bounds(&gap.area);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (x, y) in around {
                let moved = point(self.points(x * gap.width), self.points(y * gap.width));
                self.letters(&gap.letter, moved, window);
            }
        });
    }

    fn letters(&self, letters: &Letters, moved: Point<Pixels>, window: &mut Window) {
        let run = TextRun {
            len: letters.text.len(),
            font: self.font.font(letters.bold, letters.italic),
            color: color(letters.ink),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = px(self.font.size());
        let line = window
            .text_system()
            .shape_line(letters.text.clone().into(), size, &[run], None);
        let single = !letters.text.is_ascii() || letters.cells < letters.text.len();
        for run in &line.runs {
            for glyph in &run.glyphs {
                // Each letter has its own cell, wherever the font would put it.
                let (cell, inside) = if single {
                    (letters.column, glyph.position.x)
                } else {
                    (letters.column + glyph.index, px(0.))
                };
                let origin = self.cell(letters.row, cell)
                    + moved
                    + point(
                        inside,
                        self.points(self.cell.baseline as f32) + glyph.position.y,
                    );
                let (origin, size) = self.fitting(letters, run.font_id, origin, window);
                // A letter that can't be drawn leaves its cell empty.
                let _ = if glyph.is_emoji {
                    window.paint_emoji(origin, run.font_id, glyph.id, size)
                } else {
                    window.paint_glyph(origin, run.font_id, glyph.id, size, color(letters.ink))
                };
            }
        }
    }

    /// Where a letter goes and how large it is. xterm.js makes a character that is much wider than
    /// its cell only narrower. GPUI can't do that, so it gets smaller as a whole, around its middle.
    fn fitting(
        &self,
        letters: &Letters,
        font: FontId,
        origin: Point<Pixels>,
        window: &Window,
    ) -> (Point<Pixels>, Pixels) {
        let size = px(self.font.size());
        let bounds = letters.has_to_fit().and_then(|character| {
            let texts = window.text_system();
            texts.typographic_bounds(font, size, character).ok()
        });
        let Some(bounds) = bounds else {
            return (origin, size);
        };
        let width = f32::from(bounds.size.width) * self.cell.scale;
        let part = Letters::shrinks_to(width, self.cell);
        // These count upwards from the line on which letters stand. On Linux and in browsers GPUI
        // tells how much space a character takes, but not where it is. Most symbols are as high as
        // the middle of a capital letter.
        let middle = if bounds.origin == Point::default() {
            let texts = window.text_system();
            let usual = texts.resolve_font(&self.font.font(false, false));
            texts.cap_height(usual, size) / 2.
        } else {
            bounds.origin.y + bounds.size.height / 2.
        };
        let moved = point(bounds.origin.x, -middle) * (1. - part);
        (origin + moved, size * part)
    }
}

pub(crate) fn color(ink: Ink) -> Hsla {
    let Rgb(r, g, b) = ink.color;
    let [r, g, b] = [r, g, b].map(|channel| f32::from(channel) / 255.);
    Rgba {
        r,
        g,
        b,
        a: ink.alpha,
    }
    .into()
}
