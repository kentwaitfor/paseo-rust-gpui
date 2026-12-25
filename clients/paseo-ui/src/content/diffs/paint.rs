//! Paints the part of the page that is in sight.

use gpui::{
    App, Bounds, ContentMask, Hsla, Pixels, Point, TransformationMatrix, Window, fill, point, px,
    size,
};
use paseo_content::changes::Kind;
use paseo_content::diff::{
    BORDER, Body, Cell, Change, Content, Document, File, Fragment, Letter, PADDING, Section,
    Selection, Stretch,
};
use paseo_highlight::Style as CodeStyle;

use super::super::face::{Face, FaceKind, Fonts};
use super::super::style::Style;
use super::header::{self, Header};
use crate::color::Color;
use crate::theme::Theme;

/// Between a line's number and the edge of its column.
const NUMBER_GAP: f32 = 7.;
/// Where letters stand in a line.
const BASELINE: f64 = 0.78;
const STATUS_LEFT: f32 = 12.;
const STATUS_BELOW: f64 = 6.;
const SELECTED: f32 = 0.45;
/// Of a longer line only the part in sight is drawn, in steps of so many letters.
const STEP: usize = 64;
const LONG: usize = 4 * STEP;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Look {
    pub style: Style,
    pub surface: Hsla,
    border: Hsla,
    header_line: Hsla,
    pub hovered: Hsla,
    added: Hsla,
    removed: Hsla,
    modified: Hsla,
    added_ground: Hsla,
    removed_ground: Hsla,
    selected: Hsla,
    name: f32,
    count: f32,
}

impl Look {
    pub fn new(theme: &Theme, style: Style) -> Self {
        let colors = &theme.colors;
        let signals = &colors.signals;
        let sizes = theme.font_sizes;
        let tint = |color: Color, alpha| color.alpha(alpha).into();
        Self {
            style,
            surface: colors.surface0.into(),
            border: colors.border.into(),
            header_line: colors.border_accent.into(),
            hovered: colors.surface_hover.into(),
            added: signals.status_success.into(),
            removed: signals.status_danger.into(),
            modified: signals.status_warning.into(),
            added_ground: tint(signals.status_success, 0.15),
            removed_ground: tint(signals.status_danger, 0.1),
            selected: tint(colors.terminal.blue, SELECTED),
            name: sizes.base.into(),
            count: sizes.sm.into(),
        }
    }

    fn ui_face(&self, size: f32) -> Face {
        Face {
            kind: FaceKind::Text,
            size,
            ..self.style.face()
        }
    }
}

pub(super) struct Painter<'a> {
    pub bounds: Bounds<Pixels>,
    pub document: &'a Document,
    pub look: &'a Look,
    pub fonts: &'a Fonts<'a>,
    /// How far the page is scrolled, in whole pixels.
    pub scroll: f64,
    /// How far the lines of a file are scrolled.
    pub sideways: &'a dyn Fn(&File) -> f64,
    pub selection: Option<&'a Selection>,
    /// The file whose header the mouse is on.
    pub active: Option<&'a str>,
}

impl Painter<'_> {
    pub fn paint(&self, window: &mut Window, cx: &App) {
        let view = Stretch {
            top: self.scroll,
            height: self.bounds.size.height.into(),
        };
        let files = self.document.sections_in(view);
        let sections = || self.document.sections()[files.clone()].iter();
        window.paint_layer(|window| {
            for section in sections() {
                self.grounds(section, view, window);
            }
        });
        for section in sections() {
            self.texts(section, view, window);
        }
        if let Some(selection) = self.selection {
            window.paint_layer(|window| self.marks(selection, view, window));
        }
        window.paint_layer(|window| {
            for at in files.clone() {
                self.header_ground(at, window);
            }
        });
        window.paint_layer(|window| {
            for at in files {
                self.header(at, window, cx);
            }
        });
    }

    fn y(&self, y: f64) -> f32 {
        f32::from(self.bounds.top()) + (y - self.scroll) as f32
    }

    /// Fills whole pixels.
    fn fill(&self, [x, y, width, height]: [f32; 4], color: Hsla, window: &mut Window) {
        let scale = window.scale_factor();
        let snap = |place: f32| px((place * scale).round() / scale);
        let x = x + f32::from(self.bounds.left());
        let from = point(snap(x), snap(y));
        let to = point(snap(x + width), snap(y + height));
        window.paint_quad(fill(Bounds::from_corners(from, to), color));
    }

    fn grounds(&self, section: &Section, view: Stretch, window: &mut Window) {
        let width = f32::from(self.bounds.size.width);
        for row in &section.shown_rows()[section.rows_in(view)] {
            let Content::Cells(cells) = &row.content else {
                continue;
            };
            let (y, height) = (self.y(section.body() + row.top), row.height as f32);
            let column = self.document.column_width(cells) as f32;
            for (at, cell) in cells.iter() {
                let x = at as f32 * column;
                let ground = match cell.kind {
                    Kind::Added => Some(self.look.added_ground),
                    Kind::Removed => Some(self.look.removed_ground),
                    Kind::Header | Kind::Context => None,
                };
                if let Some(ground) = ground {
                    self.fill([x, y, column, height], ground, window);
                }
                let line = [x + section.gutter as f32, y, 1., height];
                self.fill(line, self.look.border, window);
            }
        }
        if !section.is_collapsed {
            let line = [0., self.y(section.bottom() - BORDER), width, BORDER as f32];
            self.fill(line, self.look.border, window);
        }
    }

    fn texts(&self, section: &Section, view: Stretch, window: &mut Window) {
        let line_height = self.document.setting().line_height;
        let face = self.look.style.code_face();
        let muted = self.look.style.muted;
        let gutter = section.gutter as f32;
        let sideways = (self.sideways)(&section.file) as f32;
        let rows = &section.shown_rows()[section.rows_in(view)];
        window.paint_layer(|window| {
            for row in rows {
                let top = section.body() + row.top;
                let Content::Cells(cells) = &row.content else {
                    let baseline = self.y(top + line_height + STATUS_BELOW);
                    let text = match section.file.body {
                        Body::Binary => "Binary file",
                        _ => "Diff too large to display",
                    };
                    self.text(text, face, [STATUS_LEFT, baseline], muted, window);
                    continue;
                };
                let baseline = self.y(top + line_height * BASELINE);
                let column = self.document.column_width(cells) as f32;
                for (at, cell) in cells.iter() {
                    let Some(number) = cell.number else { continue };
                    let color = match cell.kind {
                        Kind::Added => self.look.added,
                        Kind::Removed => self.look.removed,
                        Kind::Header | Kind::Context => muted,
                    };
                    let number = number.to_string();
                    let width = f32::from(self.fonts.shape(&number, face).width);
                    let x = at as f32 * column + gutter - NUMBER_GAP - width;
                    self.text(&number, face, [x, baseline], color, window);
                }
            }
        });
        // Unified lines, and the two columns of a split page.
        for (count, at) in [(1, 0), (2, 0), (2, 1)] {
            let cells = rows.iter().filter_map(|row| {
                let cells = row.cells().filter(|cells| cells.count() == count)?;
                Some((row.top, cells.get(at)?))
            });
            let cells: Vec<_> = cells.collect();
            if cells.is_empty() {
                continue;
            }
            let width = f32::from(self.bounds.size.width) / count as f32;
            let left = at as f32 * width + gutter + PADDING as f32;
            let room = (width - gutter - PADDING as f32).max(0.);
            let bounds = Bounds::new(
                self.bounds.origin + point(px(left), px(0.)),
                size(px(room), self.bounds.size.height),
            );
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_layer(|window| {
                    for (top, cell) in cells {
                        let place = [left - sideways, left, room];
                        self.cell(cell, &section.file, place, section.body() + top, window);
                    }
                });
            });
        }
    }

    /// The text of a cell. It starts at `x`, and is seen from `left` on.
    fn cell(
        &self,
        cell: &Cell,
        file: &File,
        [x, left, room]: [f32; 3],
        top: f64,
        window: &mut Window,
    ) {
        let line_height = self.document.setting().line_height;
        let height = f64::from(self.bounds.size.height);
        let colors = self.colors(cell, file);
        for (at, fragment) in cell.fragments().iter().enumerate() {
            let top = top + at as f64 * line_height;
            if top + line_height < self.scroll || top > self.scroll + height {
                continue;
            }
            let baseline = self.y(top + line_height * BASELINE);
            let seen = f64::from(left - x)..f64::from(left - x + room);
            let (letters, start) = in_sight(fragment, seen);
            let (Some(first), end) = (letters.first(), letters.last()) else {
                continue;
            };
            let end = end.and_then(|last| {
                let after = fragment
                    .letters
                    .partition_point(|at| at.shown <= last.shown);
                fragment.letters.get(after)
            });
            let end = end.map_or(fragment.text.len(), |letter| letter.shown);
            let text = &fragment.text[first.shown..end];
            let color = |glyph: usize| {
                let glyph = glyph + first.shown;
                let letter = letters.partition_point(|letter| letter.shown <= glyph);
                colors.at(letters[letter.saturating_sub(1)].start)
            };
            let place = [x + start as f32, baseline];
            self.glyphs(text, self.look.style.code_face(), place, color, window);
        }
    }

    fn colors(&self, cell: &Cell, file: &File) -> Colors {
        let style = &self.look.style;
        if cell.kind == Kind::Header {
            return Colors {
                ends: Vec::new(),
                otherwise: style.muted,
            };
        }
        let mut end = 0;
        let pieces = cell.pieces(file).iter().map(|piece| {
            end += piece.length;
            let name = piece.style.as_deref().and_then(CodeStyle::from_name);
            (
                end,
                name.map_or(style.foreground, |name| style.color_of(name)),
            )
        });
        Colors {
            ends: pieces.collect(),
            otherwise: style.foreground,
        }
    }

    fn text(&self, text: &str, face: Face, place: [f32; 2], color: Hsla, window: &mut Window) {
        self.glyphs(text, face, place, |_| color, window);
    }

    fn glyphs(
        &self,
        text: &str,
        face: Face,
        [x, baseline]: [f32; 2],
        color: impl Fn(usize) -> Hsla,
        window: &mut Window,
    ) {
        let scale = window.scale_factor();
        let baseline = px((baseline * scale).round() / scale);
        let start: Point<Pixels> = point(self.bounds.left() + px(x), baseline);
        let line = self.fonts.shape(text, face);
        for run in &line.runs {
            for glyph in &run.glyphs {
                let place = start + glyph.position;
                // A letter that can't be drawn is left out.
                let _ = if glyph.is_emoji {
                    window.paint_emoji(place, run.font_id, glyph.id, line.font_size)
                } else {
                    let color = color(glyph.index);
                    window.paint_glyph(place, run.font_id, glyph.id, line.font_size, color)
                };
            }
        }
    }

    fn marks(&self, selection: &Selection, view: Stretch, window: &mut Window) {
        let height = self.document.setting().line_height;
        for mark in self.document.marks(selection) {
            if mark.y + height <= view.top || mark.y >= view.top + view.height {
                continue;
            }
            let file = &self.document.sections()[mark.section].file;
            let start = mark.x - (self.sideways)(file);
            let (left, room) = mark.room;
            let (from, to) = (start.max(left), (start + mark.width).min(left + room));
            if from < to {
                let area = [
                    from as f32,
                    self.y(mark.y),
                    (to - from) as f32,
                    height as f32,
                ];
                self.fill(area, self.look.selected, window);
            }
        }
    }

    fn header_ground(&self, at: usize, window: &mut Window) {
        let file = &self.document.sections()[at].file;
        let y = self.y(self.document.header_top(at, self.scroll));
        let width = f32::from(self.bounds.size.width);
        let is_active = self.active == Some(file.path.as_str());
        let ground = if is_active {
            self.look.hovered
        } else {
            self.look.surface
        };
        self.fill([0., y, width, header::HEIGHT], ground, window);
        let line = [0., y + header::HEIGHT - 1., width, 1.];
        self.fill(line, self.look.header_line, window);
    }

    fn header(&self, at: usize, window: &mut Window, cx: &App) {
        let look = self.look;
        let file = &self.document.sections()[at].file;
        let y = self.y(self.document.header_top(at, self.scroll));
        let (name, count) = (look.ui_face(look.name), look.ui_face(look.count));
        let width = f32::from(self.bounds.size.width);
        let header = Header::new(file, width, name, count, self.fonts);
        let middle = y + header::CONTENT / 2.;
        let parts = [
            (&header.additions, count, look.added),
            (&header.deletions, count, look.removed),
            (&header.name, name, look.style.foreground),
            (&header.folder, name, look.style.muted),
        ];
        for (part, face, color) in parts {
            let place = [part.x, middle + self.fonts.below_middle(face) + 1.];
            self.text(&part.text, face, place, color, window);
        }
        let (kind, icon) = header::icon(file.change);
        let color = match file.change {
            Change::Added => look.added,
            Change::Deleted => look.removed,
            Change::Modified => look.modified,
        };
        let place = point(
            self.bounds.left() + px(header.icon),
            px(middle - header::ICON / 2.),
        );
        // One that can't be drawn is left out.
        let _ = window.paint_svg(
            Bounds::new(place, size(px(header::ICON), px(header::ICON))),
            kind.into(),
            Some(icon.as_bytes()),
            TransformationMatrix::default(),
            color,
            cx,
        );
    }
}

/// The colors of a line, each up to a certain place.
struct Colors {
    ends: Vec<(usize, Hsla)>,
    otherwise: Hsla,
}

impl Colors {
    fn at(&self, place: usize) -> Hsla {
        let piece = self.ends.partition_point(|(end, _)| *end <= place);
        self.ends
            .get(piece)
            .map_or(self.otherwise, |(_, color)| *color)
    }
}

/// The letters that are seen, and where the first of them starts. There may be some more on both sides.
fn in_sight(fragment: &Fragment, seen: std::ops::Range<f64>) -> (&[Letter], f64) {
    let letters = &fragment.letters;
    if letters.len() <= LONG {
        return (letters, 0.);
    }
    let mut start = 0.;
    let (mut first, mut last) = ((0, 0.), letters.len());
    for (at, step) in letters.chunks(STEP).enumerate() {
        if start < seen.start {
            first = (at * STEP, start);
        }
        if start > seen.end {
            last = at * STEP;
            break;
        }
        start += step.iter().map(|letter| letter.width).sum::<f64>();
    }
    (&letters[first.0..last], first.1)
}
