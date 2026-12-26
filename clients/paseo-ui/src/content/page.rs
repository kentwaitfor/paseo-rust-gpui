//! Puts the blocks of a document where they belong for a certain width.
//!
//! The places are what a browser finds for the original: blocks below each other whose margins
//! overlap, lines of text, and tables whose columns share the width by what is in them.

use std::cmp::Ordering;
use std::rc::Rc;

use gpui::{Bounds, Hsla, Pixels, black, point, px, size};
use paseo_content::markdown::Admonition;
use paseo_content::markdown::copy::Spot;

use super::blocks::{
    Block, Blocks, Bullet, Content, Copies, Equation, Figure, Group, InText, Marker, Table, Text,
};
use super::face::{Face, Fonts, Reach};
use super::formula::Piece;
use super::passage::{Line, ObjectKind, Passage};
use super::stops::{self, Stop};
use super::style::{
    CELL_PADDING, CODE_RADIUS, FORMULA_PADDING, PICTURE_HEIGHT, PICTURE_RADIUS, TABLE_BORDER,
    TABLE_RADIUS, VIDEO_ASPECT,
};

/// In points, from the corner of the document.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(self.x), px(self.y)),
            size: size(px(self.width), px(self.height)),
        }
    }
}

/// A document that is ready to be painted.
#[derive(Debug, Clone, Default)]
pub(crate) struct Page {
    pub height: f32,
    /// In the order in which they are painted, all below the text.
    pub shapes: Vec<Placed<Shape>>,
    pub texts: Vec<Placed<SetText>>,
    pub checkboxes: Vec<Placed<Checkbox>>,
    pub pictures: Vec<Placed<PlacedPicture>>,
    pub diagrams: Vec<Placed<PlacedDiagram>>,
    pub formulas: Vec<Placed<PlacedFormula>>,
    /// Tables and formulas that are wider than the page, by their number.
    pub scrolled: Vec<Scrolled>,
    pub buttons: Vec<Button>,
    /// Where the keyboard can go.
    pub stops: Vec<Stop>,
}

/// Something, and in which scrolled part it is, if it is in one.
#[derive(Debug, Clone)]
pub(crate) struct Placed<T> {
    pub item: T,
    pub scrolled: Option<usize>,
}

#[derive(Debug, Clone)]
pub(crate) enum Shape {
    Fill {
        area: Area,
        color: Hsla,
        corners: Corners,
    },
    /// Only what is in a round frame of an area.
    Cut {
        area: Area,
        color: Hsla,
        frame: Area,
        radius: f32,
    },
    Bullet {
        shape: Bullet,
        area: Area,
        color: Hsla,
    },
    Icon {
        kind: Admonition,
        area: Area,
        color: Hsla,
    },
}

/// How round each corner is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Corners {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl Corners {
    pub fn all(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SetText {
    pub passage: Rc<Passage>,
    pub lines: Vec<Line>,
    pub x: f32,
    pub y: f32,
    /// How wide a space of its font is.
    pub space: f32,
    /// How high its font is.
    pub reach: Reach,
    /// Whether it can be selected. Markers can't.
    pub is_marker: bool,
}

impl SetText {
    /// Where a part of a line is, as high as its letters are.
    pub fn area(&self, line: &Line, start: usize, end: usize) -> Area {
        let left = self.x + line.x - self.passage.x(line.range.start);
        let reaches = self
            .passage
            .stretches_in(start..end)
            .map(|stretch| stretch.reach);
        let reach = reaches.reduce(|all, reach| all.max(reach));
        let (above, below) = reach.map_or((0., 0.), |reach| (reach.above, reach.below));
        Area {
            x: left + self.passage.x(start),
            y: self.y + line.baseline - above,
            width: self.passage.x(end) - self.passage.x(start),
            height: above + below,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Checkbox {
    pub area: Area,
    pub is_checked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlacedPicture {
    /// Which figure of the document it is.
    pub figure: usize,
    pub area: Area,
    pub origin: Spot,
    /// Whether it stands in a line. Then it fills its area, and otherwise only as much of it as its shape allows.
    pub is_inline: bool,
}

/// A part of a formula.
#[derive(Debug, Clone)]
pub(crate) struct PlacedFormula {
    pub piece: Rc<Piece>,
    pub area: Area,
    pub color: Hsla,
    pub origin: Spot,
    pub is_inline: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlacedDiagram {
    /// Which diagram of the document it is.
    pub number: usize,
    pub area: Area,
    /// Where its source starts and ends, if people see the picture in its place.
    pub whole: Option<(Spot, Spot)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Scrolled {
    pub area: Area,
    /// How wide everything in it is.
    pub width: f32,
}

/// The button that copies a block, shown when the mouse is over the block.
#[derive(Debug, Clone)]
pub(crate) struct Button {
    pub block: Area,
    pub copies: Copies,
}

/// Lays a document out.
pub(crate) fn lay(blocks: &Blocks, width: f32, fonts: &Fonts) -> Page {
    let mut layer = Layer {
        fonts,
        figures: &blocks.figures,
        formulas: &blocks.formulas,
        page: Page::default(),
        scrolled: None,
    };
    let mut y = 0.;
    for block in &blocks.blocks {
        // Only here margins don't overlap.
        let mut flow = Flow { y, margin: 0. };
        flow.margin(block.above);
        layer.content(&block.content, 0., width, &mut flow);
        flow.settle();
        y = flow.y + block.below;
    }
    let mut page = layer.page;
    page.height = y;
    page.stops = stops::find(&page, blocks);
    page
}

/// Something in a page that a selection can start or end at, and whether its end is closest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Closest {
    Letter {
        text: usize,
        letter: usize,
        is_after: bool,
    },
    /// A picture, a diagram or a formula that is not in a text.
    Whole {
        start: Spot,
        end: Spot,
        is_after: bool,
    },
}

/// Where a selection starts or ends: a line without a width, and the table that cuts it off.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Edge {
    pub line: Area,
    pub table: Option<Area>,
}

/// First how far up or down, and then how far to the side.
type Distance = (f32, f32);

fn outside(at: f32, start: f32, end: f32) -> f32 {
    (start - at).max(at - end).max(0.)
}

fn compared(a: Distance, b: Distance) -> Ordering {
    a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
}

impl Page {
    /// How far a table of the page is scrolled to the side.
    pub fn scroll(scrolls: &[f32], scrolled: Option<usize>) -> f32 {
        scrolled
            .and_then(|at| scrolls.get(at))
            .copied()
            .unwrap_or_default()
    }

    /// What is closest to a place.
    pub fn closest(&self, x: f32, y: f32, scrolls: &[f32]) -> Option<Closest> {
        let letter = self.letter_at(x, y, scrolls);
        let pictures = self
            .pictures
            .iter()
            .filter(|picture| !picture.item.is_inline);
        let single = |area, scrolled, origin| (area, scrolled, origin, Spot { at: 1, ..origin });
        let pictures =
            pictures.map(|Placed { item, scrolled }| single(item.area, *scrolled, item.origin));
        let formulas = self
            .formulas
            .iter()
            .filter(|formula| !formula.item.is_inline)
            .map(|Placed { item, scrolled }| single(item.area, *scrolled, item.origin));
        let diagrams = self
            .diagrams
            .iter()
            .filter_map(|Placed { item, scrolled }| {
                let (start, end) = item.whole?;
                Some((item.area, *scrolled, start, end))
            });
        let wholes = pictures.chain(formulas).chain(diagrams);
        let wholes = wholes.map(|(area, scrolled, start, end)| {
            let x = x + Self::scroll(scrolls, scrolled);
            let bottom = area.y + area.height;
            let distance = (outside(y, area.y, bottom), outside(x, area.x, area.right()));
            let is_after = y >= bottom || y >= area.y && x > area.x + area.width / 2.;
            let whole = Closest::Whole {
                start,
                end,
                is_after,
            };
            (distance, whole)
        });
        let whole = wholes.min_by(|a, b| compared(a.0, b.0));
        match (letter, whole) {
            (Some((of_letter, _)), Some((distance, whole)))
                if compared(distance, of_letter).is_lt() =>
            {
                Some(whole)
            }
            (None, Some((_, whole))) => Some(whole),
            (letter, _) => letter.map(|(_, letter)| letter),
        }
    }

    /// Where the letter at a spot starts from above, without the space that its line has around it.
    pub fn top_of(&self, spot: Spot) -> Option<f32> {
        let texts = self.texts.iter().map(|text| &text.item);
        texts.filter(|text| !text.is_marker).find_map(|text| {
            let passage = &text.passage;
            let at = passage.place_of(spot);
            let is_there = at < passage.text.len() && passage.origin(at).leaf == spot.leaf;
            let mut lines = text.lines.iter().filter(|_| is_there);
            let line = lines.find(|line| line.range.contains(&at))?;
            let stretch = passage.stretches_in(at..at + 1).next()?;
            Some(text.y + line.baseline - stretch.reach.above)
        })
    }

    /// Where a selection starts or ends that does so at a spot. `None` if nothing after it, or before it, is in the page.
    pub fn edge(&self, spot: Spot, is_end: bool, scrolls: &[f32]) -> Option<Edge> {
        let texts = self.texts.iter().filter(|text| !text.item.is_marker);
        let start = |text: &&Placed<SetText>| text.item.passage.origin(0);
        let Placed { item, scrolled } = if is_end {
            texts.filter(|text| start(text) < spot).max_by_key(start)?
        } else {
            let texts = texts.filter(|text| text.item.passage.end() > spot);
            texts.min_by_key(start)?
        };
        let (passage, lines) = (&item.passage, &item.lines);
        let at = passage.place_of(spot);
        let (line, x) = if is_end {
            let until = lines.partition_point(|line| line.range.start < at);
            lines[..until].iter().rev().find_map(|line| {
                let marked = passage.marked(line, &(0..at), false, 0.);
                Some((line, marked.last()?.1))
            })?
        } else {
            let from = lines.partition_point(|line| line.range.end <= at);
            lines[from..].iter().find_map(|line| {
                let marked = passage.marked(line, &(at..passage.text.len()), false, 0.);
                Some((line, marked.first()?.0))
            })?
        };
        Some(Edge {
            line: Area {
                x: item.x + x - Self::scroll(scrolls, *scrolled),
                y: item.y + line.top,
                width: 0.,
                height: line.height,
            },
            table: scrolled.map(|at| self.scrolled[at].area),
        })
    }

    fn letter_at(&self, x: f32, y: f32, scrolls: &[f32]) -> Option<(Distance, Closest)> {
        let texts = self
            .texts
            .iter()
            .enumerate()
            .filter(|(_, text)| !text.item.is_marker && !text.item.passage.text.is_empty());
        let distance = |text: &Placed<SetText>| {
            let SetText {
                lines,
                x: left,
                y: top,
                ..
            } = &text.item;
            let x = x + Self::scroll(scrolls, text.scrolled);
            let bottom = lines.last().map_or(0., |line| line.top + line.height);
            let start = lines.iter().map(|line| line.x).fold(f32::MAX, f32::min);
            let end = lines
                .iter()
                .map(|line| line.x + line.width)
                .fold(0., f32::max);
            (
                outside(y, *top, top + bottom),
                outside(x, left + start, left + end),
            )
        };
        let (at, text) = texts.min_by(|(_, a), (_, b)| compared(distance(a), distance(b)))?;
        let distance = distance(text);
        let x = x + Self::scroll(scrolls, text.scrolled) - text.item.x;
        let y = y - text.item.y;
        let lines = &text.item.lines;
        let line = lines
            .iter()
            .find(|line| y < line.top + line.height)
            .or(lines.last())?;
        let (letter, is_after) = text.item.passage.letter_at(line, x);
        let letter = Closest::Letter {
            text: at,
            letter,
            is_after,
        };
        Some((distance, letter))
    }
}

#[cfg(feature = "driver")]
impl Page {
    /// Where each piece of text is on each line: what it says, and its left, top, width and height.
    pub fn places(&self) -> Vec<(String, [f32; 4])> {
        let mut places: Vec<(String, [f32; 4])> = Vec::new();
        for text in self
            .texts
            .iter()
            .map(|text| &text.item)
            .filter(|text| !text.is_marker)
        {
            let passage = &text.passage;
            for line in &text.lines {
                let mut last = None;
                for stretch in passage.stretches_in(line.range.clone()) {
                    let start = line.range.start.max(stretch.range.start);
                    let end = line.range.end.min(stretch.range.end);
                    for (at, _) in passage.text[start..end].char_indices() {
                        let at = start + at;
                        let next = at + passage.text[at..].chars().next().map_or(0, char::len_utf8);
                        let x = |at| text.x + line.x + at - passage.x(line.range.start);
                        let leaf = passage.origin(at).leaf;
                        let right = if next == stretch.range.end {
                            x(stretch.x + f32::from(stretch.glyphs.width))
                        } else {
                            x(passage.letter_x(next))
                        };
                        if last != Some((leaf, stretch.range.start)) {
                            // The original may have spaces at the start as a piece of their own.
                            if passage.text[at..next].trim().is_empty() {
                                continue;
                            }
                            let top = text.y + line.baseline - stretch.reach.above;
                            let height = stretch.reach.above + stretch.reach.below;
                            let place = [x(passage.letter_x(at)), top, 0., height];
                            places.push((String::new(), place));
                            last = Some((leaf, stretch.range.start));
                        }
                        let (said, place) = places.last_mut().expect("one was added above");
                        said.push_str(&passage.text[at..next]);
                        place[2] = right - place[0];
                    }
                }
            }
        }
        places
    }
}

/// How far down the blocks reach, and the margin that the next one may share.
#[derive(Debug, Clone, Copy)]
struct Flow {
    y: f32,
    margin: f32,
}

impl Flow {
    fn margin(&mut self, margin: f32) {
        self.margin = self.margin.max(margin);
    }

    /// Something is here, so that the margin before it is over.
    fn settle(&mut self) -> f32 {
        self.y += std::mem::take(&mut self.margin);
        self.y
    }
}

struct Layer<'f> {
    fonts: &'f Fonts<'f>,
    figures: &'f [Figure],
    formulas: &'f [InText],
    page: Page,
    scrolled: Option<usize>,
}

impl Layer<'_> {
    fn placed<T>(&self, item: T) -> Placed<T> {
        Placed {
            item,
            scrolled: self.scrolled,
        }
    }

    fn fill(&mut self, area: Area, color: Hsla, corners: Corners) {
        let shape = self.placed(Shape::Fill {
            area,
            color,
            corners,
        });
        self.page.shapes.push(shape);
    }

    fn block(&mut self, block: &Block, x: f32, width: f32, flow: &mut Flow) {
        flow.margin(block.above);
        self.content(&block.content, x, width, flow);
        flow.margin(block.below);
    }

    fn content(&mut self, content: &Content, x: f32, width: f32, flow: &mut Flow) {
        match content {
            Content::Text(text) => {
                let y = flow.settle();
                flow.y += self.text(text, x, y, width);
            }
            Content::Group(group) => self.group(group, x, width, flow),
            Content::Rule(color) => {
                let y = flow.settle();
                self.fill(
                    Area {
                        x,
                        y,
                        width,
                        height: 1.,
                    },
                    *color,
                    Corners::default(),
                );
                flow.y += 1.;
            }
            Content::Table(table) => {
                let y = flow.settle();
                flow.y += self.table(table, x, y, width);
            }
            Content::Picture(figure) => {
                let y = flow.settle();
                self.picture(*figure, x, y, width);
                flow.y += PICTURE_HEIGHT;
            }
            Content::Diagram(diagram) => {
                let y = flow.settle();
                let area = Area {
                    x,
                    y,
                    width,
                    height: diagram.frame.height(width),
                };
                self.fill(area, diagram.surface, Corners::all(CODE_RADIUS));
                let placed = self.placed(PlacedDiagram {
                    number: diagram.number,
                    area,
                    whole: Some(diagram.whole),
                });
                self.page.diagrams.push(placed);
                flow.y += area.height;
            }
            Content::Formula(equation) => {
                let y = flow.settle();
                flow.y += self.equation(equation, x, y, width);
            }
            // GPUI can't play it.
            Content::Video => {
                let y = flow.settle();
                let height = width / VIDEO_ASPECT;
                let area = Area {
                    x,
                    y,
                    width,
                    height,
                };
                self.fill(area, black(), Corners::all(PICTURE_RADIUS));
                flow.y += height;
            }
        }
    }

    fn text(&mut self, text: &Text, x: f32, y: f32, width: f32) -> f32 {
        let lines = text.passage.lines(width, text.setting, self.fonts);
        let height = height_of(&lines);
        self.set(&text.passage, lines, text.setting.face, x, y);
        height
    }

    fn set(&mut self, passage: &Rc<Passage>, lines: Vec<Line>, face: Face, x: f32, y: f32) {
        for (at, object) in &passage.objects {
            let Some(line) = lines.iter().find(|line| line.range.contains(at)) else {
                continue;
            };
            let left = line.x + passage.letter_x(*at) - passage.x(line.range.start);
            let area = Area {
                x: x + left + object.margin.left,
                y: y + line.baseline - object.above(face, self.fonts),
                width: object.width,
                height: object.height,
            };
            match object.kind {
                ObjectKind::Checkbox { is_checked } => {
                    let checkbox = self.placed(Checkbox { area, is_checked });
                    self.page.checkboxes.push(checkbox);
                }
                ObjectKind::Picture(figure) => {
                    let picture = self.placed(PlacedPicture {
                        figure,
                        area,
                        origin: self.figures[figure].origin,
                        is_inline: true,
                    });
                    self.page.pictures.push(picture);
                }
                ObjectKind::Formula(at) => {
                    let InText {
                        piece,
                        color,
                        origin,
                    } = self.formulas[at].clone();
                    let formula = self.placed(PlacedFormula {
                        piece,
                        area,
                        color,
                        origin,
                        is_inline: true,
                    });
                    self.page.formulas.push(formula);
                }
            }
        }
        let space = f32::from(self.fonts.shape(" ", face).width);
        let text = self.placed(SetText {
            passage: passage.clone(),
            lines,
            x,
            y,
            space,
            reach: self.fonts.reach(face),
            is_marker: false,
        });
        self.page.texts.push(text);
    }

    /// Sets a formula in the middle, and tells how high it is. Whoever reads scrolls one that is too wide.
    fn equation(&mut self, equation: &Equation, x: f32, y: f32, width: f32) -> f32 {
        let width_of = |row: &[Rc<Piece>]| row.iter().map(|piece| piece.width).sum::<f32>();
        let room = (width - 2. * FORMULA_PADDING).max(0.);
        let widest = equation.rows.iter().map(|row| width_of(row));
        let full = widest.fold(0., f32::max) + FORMULA_PADDING;
        let outer_scrolled = self.scrolled;
        if full > width + 0.01 && self.scrolled.is_none() {
            self.scrolled = Some(self.page.scrolled.len());
            let area = Area {
                x,
                y,
                width,
                height: 0.,
            };
            self.page.scrolled.push(Scrolled { area, width: full });
        }
        let mut top = y + FORMULA_PADDING;
        for (at, row) in equation.rows.iter().enumerate() {
            // The number is beside the first one.
            let tag = equation.tag.as_slice();
            let tag = if at == 0 { tag } else { &[] };
            let reach = row.iter().chain(tag).map(|piece| piece.reach);
            let Some(reach) = reach.reduce(Reach::max) else {
                continue;
            };
            let used = width_of(row);
            let start = x + FORMULA_PADDING + ((room - used) / 2.).max(0.);
            let end = x + FORMULA_PADDING + room - width_of(tag);
            for (mut left, pieces) in [(start, row.as_slice()), (end, tag)] {
                for piece in pieces {
                    let formula = self.placed(PlacedFormula {
                        piece: piece.clone(),
                        area: Area {
                            x: left,
                            y: top + reach.above - piece.reach.above,
                            width: piece.width,
                            height: piece.reach.above + piece.reach.below,
                        },
                        color: equation.color,
                        origin: equation.origin,
                        is_inline: false,
                    });
                    self.page.formulas.push(formula);
                    left += piece.width;
                }
            }
            top += reach.above + reach.below;
        }
        let height = top + FORMULA_PADDING - y;
        if self.scrolled != outer_scrolled
            && let Some(scrolled) = self.page.scrolled.last_mut()
        {
            scrolled.area.height = height;
        }
        self.scrolled = outer_scrolled;
        height
    }

    fn group(&mut self, group: &Group, x: f32, width: f32, flow: &mut Flow) {
        let Group { padding, .. } = group;
        let is_box = group.surface.is_some() || group.icon.is_some();
        let edge = group.edge.map_or(0., |(_, width)| width);
        let first_text = self.page.texts.len();
        let first_picture = self.page.pictures.len();
        // The box is painted below what is in it, but how high it is comes out later.
        let first_shape = self.page.shapes.len();
        let mut inner = *flow;
        let top = if is_box { inner.settle() } else { inner.y };
        inner.y += padding.top;
        let left = x + edge + padding.left;
        let inner_width = (width - edge - padding.left - padding.right).max(0.);
        for child in &group.children {
            self.block(child, left, inner_width, &mut inner);
        }
        if is_box {
            inner.settle();
        }
        let bottom = inner.y;
        inner.y += padding.bottom;
        *flow = inner;
        let area = Area {
            x,
            y: top,
            width,
            height: inner.y - top,
        };
        let mut shapes = Vec::new();
        if let Some(color) = group.surface {
            shapes.push(Shape::Fill {
                area,
                color,
                corners: Corners::all(group.radius),
            });
        }
        if let Some((color, width)) = group.edge {
            let area = Area { width, ..area };
            shapes.push(Shape::Fill {
                area,
                color,
                corners: Corners::default(),
            });
        }
        if let Some((kind, size, color)) = group.icon {
            let y = area.y + (area.height - size) / 2.;
            let area = Area {
                x,
                y,
                width: size,
                height: size,
            };
            shapes.push(Shape::Icon { kind, area, color });
        }
        let shapes: Vec<_> = shapes.into_iter().map(|shape| self.placed(shape)).collect();
        self.page.shapes.splice(first_shape..first_shape, shapes);
        if let Some(number) = group.diagram {
            let placed = self.placed(PlacedDiagram {
                number,
                area,
                whole: None,
            });
            self.page.diagrams.push(placed);
        }
        if let Some(copies) = &group.copies {
            self.page.buttons.push(Button {
                block: area,
                copies: copies.clone(),
            });
        }
        if let Some(marker) = &group.marker {
            let line = self.page.texts[first_text..].iter().find_map(|text| {
                let line = text.item.lines.first()?;
                (!text.item.is_marker).then_some(text.item.y + line.baseline)
            });
            // Next to a picture it is at the bottom.
            let has_picture = self.page.pictures.len() > first_picture;
            let below = has_picture.then_some(bottom + 0.5);
            if let Some(baseline) = line.or(below) {
                self.marker(marker, left, baseline);
            }
        }
    }

    fn marker(&mut self, marker: &Marker, right: f32, baseline: f32) {
        match marker {
            Marker::Bullet { shape, face, color } => {
                // Whole pixels, as in Chromium.
                let ascent = self.fonts.reach(*face).above * self.fonts.scale;
                let part = (ascent * 2. / 3.).floor();
                let extent = ((part + 1.) / 2.).floor() / self.fonts.scale;
                let area = Area {
                    x: right - (part + 7.) / self.fonts.scale,
                    y: baseline - (ascent - (3. * (ascent - part) / 2.).floor()) / self.fonts.scale,
                    width: extent,
                    height: extent,
                };
                let shape = self.placed(Shape::Bullet {
                    shape: *shape,
                    area,
                    color: *color,
                });
                self.page.shapes.push(shape);
            }
            Marker::Number(passage) => {
                let width = passage.x(passage.text.len());
                let line = Line {
                    range: 0..passage.text.len(),
                    text_end: passage.text.len(),
                    x: 0.,
                    width,
                    top: 0.,
                    baseline: 0.,
                    height: 0.,
                };
                let text = SetText {
                    passage: passage.clone(),
                    lines: vec![line],
                    x: right - width,
                    y: baseline,
                    space: 0.,
                    reach: Reach::default(),
                    is_marker: true,
                };
                let text = self.placed(text);
                self.page.texts.push(text);
            }
        }
    }

    /// Sets what is in a cell, and tells how high it is.
    fn cell<'a>(&self, cell: &'a [Block], width: f32) -> (Vec<Part<'a>>, f32) {
        let mut height = 0.;
        let parts = cell.iter().filter_map(|block| match &block.content {
            Content::Text(text) => {
                let lines = text.passage.lines(width, text.setting, self.fonts);
                height += height_of(&lines);
                Some(Part::Text(text, lines))
            }
            Content::Picture(figure) => {
                height += PICTURE_HEIGHT + block.below;
                Some(Part::Picture(*figure, block.below))
            }
            _ => None,
        });
        (parts.collect(), height)
    }

    fn picture(&mut self, figure: usize, x: f32, y: f32, width: f32) {
        let area = Area {
            x,
            y,
            width,
            height: PICTURE_HEIGHT,
        };
        let picture = self.placed(PlacedPicture {
            figure,
            area,
            origin: self.figures[figure].origin,
            is_inline: false,
        });
        self.page.pictures.push(picture);
    }

    fn table(&mut self, table: &Table, x: f32, y: f32, width: f32) -> f32 {
        // Neighbors share a border, so that each cell has half of it on each side.
        let half = TABLE_BORDER / 2.;
        let [beside, above] = CELL_PADDING.map(|padding| padding + half);
        let widths = columns(table, self.figures, width - 2. * half, 2. * beside);
        let inner: f32 = widths.iter().sum();
        let full = inner + 2. * half;
        let outer_scrolled = self.scrolled;
        if full > width + 0.01 && self.scrolled.is_none() {
            self.scrolled = Some(self.page.scrolled.len());
            let area = Area {
                x,
                y,
                width,
                height: 0.,
            };
            self.page.scrolled.push(Scrolled { area, width: full });
        }
        let mut lines = vec![y];
        let mut top = y + half;
        let mut surfaces = Vec::with_capacity(table.rows.len());
        for row in &table.rows {
            let set: Vec<_> = row
                .cells
                .iter()
                .zip(&widths)
                .map(|(cell, width)| self.cell(cell, width - 2. * beside))
                .collect();
            let content = set.iter().map(|(_, height)| *height).fold(0., f32::max);
            let height = content + 2. * above;
            surfaces.push((
                Area {
                    x: x + half,
                    y: top,
                    width: inner,
                    height,
                },
                row.surface,
            ));
            let mut left = x + half;
            for ((parts, height), width) in set.into_iter().zip(&widths) {
                let offset = (content - height) / 2.;
                let offset = (offset * self.fonts.scale).floor() / self.fonts.scale;
                let (x, mut y) = (left + beside, top + above + offset);
                for part in parts {
                    match part {
                        Part::Text(text, lines) => {
                            let height = height_of(&lines);
                            self.set(&text.passage, lines, text.setting.face, x, y);
                            y += height;
                        }
                        Part::Picture(figure, below) => {
                            self.picture(figure, x, y, width - 2. * beside);
                            y += PICTURE_HEIGHT + below;
                        }
                    }
                }
                left += width;
            }
            top += height;
            lines.push(top - half);
        }
        let bottom = top + half;
        let frame = Area {
            x,
            y,
            width: full,
            height: bottom - y,
        };
        let mut fill = |area: Area, color, is_outer: bool| {
            let shape = if is_outer {
                Shape::Cut {
                    area,
                    color,
                    frame,
                    radius: TABLE_RADIUS,
                }
            } else {
                Shape::Fill {
                    area,
                    color,
                    corners: Corners::default(),
                }
            };
            let shape = self.placed(shape);
            self.page.shapes.push(shape);
        };
        let last = surfaces.len().saturating_sub(1);
        for (at, (area, color)) in surfaces.into_iter().enumerate() {
            fill(area, color, at == 0 || at == last);
        }
        let last = lines.len() - 1;
        for (at, y) in lines.into_iter().enumerate() {
            let area = Area {
                y,
                height: TABLE_BORDER,
                ..frame
            };
            fill(area, table.border, at == 0 || at == last);
        }
        let mut left = x;
        for at in 0..=widths.len() {
            let area = Area {
                x: left,
                width: TABLE_BORDER,
                ..frame
            };
            fill(area, table.border, at == 0 || at == widths.len());
            left += widths.get(at).copied().unwrap_or_default();
        }
        if self.scrolled != outer_scrolled
            && let Some(scrolled) = self.page.scrolled.last_mut()
        {
            scrolled.area.height = bottom - y;
        }
        self.scrolled = outer_scrolled;
        bottom - y
    }
}

/// What is in a cell of a table.
enum Part<'a> {
    Text(&'a Text, Vec<Line>),
    /// Which figure it is, and the space below it.
    Picture(usize, f32),
}

fn height_of(lines: &[Line]) -> f32 {
    lines.last().map_or(0., |line| line.top + line.height)
}

/// How wide each column is: what it needs, and a share of the rest.
fn columns(table: &Table, figures: &[Figure], room: f32, padding: f32) -> Vec<f32> {
    let mut least = vec![padding; table.columns];
    let mut full = least.clone();
    for row in &table.rows {
        for (at, cell) in row.cells.iter().enumerate().take(table.columns) {
            for block in cell {
                let (least_width, full_width) = match &block.content {
                    Content::Text(text) => (text.passage.least_width(), text.passage.full_width()),
                    Content::Picture(figure) => (0., PICTURE_HEIGHT * figures[*figure].aspect),
                    _ => continue,
                };
                least[at] = least[at].max(least_width + padding);
                full[at] = full[at].max(full_width + padding);
            }
        }
    }
    let (least_sum, full_sum): (f32, f32) = (least.iter().sum(), full.iter().sum());
    if room >= full_sum {
        return full.iter().map(|full| full * room / full_sum).collect();
    }
    if room <= least_sum {
        return least;
    }
    let share = (room - least_sum) / (full_sum - least_sum);
    least
        .iter()
        .zip(&full)
        .map(|(least, full)| least + (full - least) * share)
        .collect()
}
