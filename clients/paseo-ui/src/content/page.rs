//! Puts the blocks of a document where they belong for a certain width.
//!
//! The places are what a browser finds for the original: blocks below each other whose margins
//! overlap, lines of text, and tables whose columns share the width by what is in them.

use std::rc::Rc;

use gpui::{Bounds, Hsla, Pixels, point, px, size};
use paseo_content::markdown::Admonition;

use super::blocks::{Block, Blocks, Bullet, Content, Copies, Group, Marker, Table, Text};
use super::face::{Face, Fonts};
use super::passage::{Line, ObjectKind, Passage};
use super::style::{CELL_PADDING, PICTURE_HEIGHT, TABLE_BORDER, TABLE_RADIUS};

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
    pub objects: Vec<Placed<(ObjectKind, Area)>>,
    /// Tables that are wider than the page, by their number.
    pub scrolled: Vec<Scrolled>,
    pub buttons: Vec<Button>,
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
    /// Whether it can be selected. Markers can't.
    pub is_marker: bool,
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
        page: Page::default(),
        scrolled: None,
    };
    let mut y = 0.;
    for block in &blocks.blocks {
        // Only here margins don't overlap.
        let mut flow = Flow { y, margin: 0. };
        layer.block(block, 0., width, &mut flow);
        y = flow.y + flow.margin;
    }
    layer.page.height = y;
    layer.page
}

impl Page {
    /// How far a table of the page is scrolled to the side.
    pub fn scroll(scrolls: &[f32], scrolled: Option<usize>) -> f32 {
        scrolled
            .and_then(|at| scrolls.get(at))
            .copied()
            .unwrap_or_default()
    }

    /// The letter closest to a place: in which text, where in it, and whether its end is closest.
    pub fn letter_at(&self, x: f32, y: f32, scrolls: &[f32]) -> Option<(usize, usize, bool)> {
        let outside = |at: f32, start: f32, end: f32| (start - at).max(at - end).max(0.);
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
        let (at, text) = texts.min_by(|(_, a), (_, b)| {
            distance(a)
                .partial_cmp(&distance(b))
                .expect("places are numbers")
        })?;
        let x = x + Self::scroll(scrolls, text.scrolled) - text.item.x;
        let y = y - text.item.y;
        let lines = &text.item.lines;
        let line = lines
            .iter()
            .find(|line| y < line.top + line.height)
            .or(lines.last())?;
        let (letter, is_after) = text.item.passage.letter_at(line, x);
        Some((at, letter, is_after))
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
        match &block.content {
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
            Content::Picture(picture) | Content::Video(picture) => {
                let y = flow.settle();
                let area = Area {
                    x,
                    y,
                    width,
                    height: PICTURE_HEIGHT,
                };
                let object = self.placed((ObjectKind::Picture(*picture), area));
                self.page.objects.push(object);
                flow.y += PICTURE_HEIGHT;
            }
        }
        flow.margin(block.below);
    }

    fn text(&mut self, text: &Text, x: f32, y: f32, width: f32) -> f32 {
        let lines = text.passage.lines(width, text.setting, self.fonts);
        let height = lines.last().map_or(0., |line| line.top + line.height);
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
            let object = self.placed((object.kind, area));
            self.page.objects.push(object);
        }
        let space = f32::from(self.fonts.shape(" ", face).width);
        let text = self.placed(SetText {
            passage: passage.clone(),
            lines,
            x,
            y,
            space,
            is_marker: false,
        });
        self.page.texts.push(text);
    }

    fn group(&mut self, group: &Group, x: f32, width: f32, flow: &mut Flow) {
        let Group { padding, .. } = group;
        let is_box = group.surface.is_some() || group.icon.is_some();
        let edge = group.edge.map_or(0., |(_, width)| width);
        let first_text = self.page.texts.len();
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
            if let Some(baseline) = line {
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
                    is_marker: true,
                };
                let text = self.placed(text);
                self.page.texts.push(text);
            }
        }
    }

    fn table(&mut self, table: &Table, x: f32, y: f32, width: f32) -> f32 {
        // Neighbors share a border, so that each cell has half of it on each side.
        let half = TABLE_BORDER / 2.;
        let [beside, above] = CELL_PADDING.map(|padding| padding + half);
        let widths = columns(table, width - 2. * half, 2. * beside);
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
                .map(|(cell, width)| {
                    cell.passage
                        .lines(width - 2. * beside, cell.setting, self.fonts)
                })
                .collect();
            let height_of =
                |lines: &Vec<Line>| lines.last().map_or(0., |line| line.top + line.height);
            let content = set.iter().map(height_of).fold(0., f32::max);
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
            for ((cell, lines), width) in row.cells.iter().zip(set).zip(&widths) {
                let offset = (content - height_of(&lines)) / 2.;
                let offset = (offset * self.fonts.scale).floor() / self.fonts.scale;
                self.set(
                    &cell.passage,
                    lines,
                    cell.setting.face,
                    left + beside,
                    top + above + offset,
                );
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

/// How wide each column is: what it needs, and a share of the rest.
fn columns(table: &Table, room: f32, padding: f32) -> Vec<f32> {
    let mut least = vec![padding; table.columns];
    let mut full = least.clone();
    for row in &table.rows {
        for (at, cell) in row.cells.iter().enumerate().take(table.columns) {
            least[at] = least[at].max(cell.passage.least_width() + padding);
            full[at] = full[at].max(cell.passage.full_width() + padding);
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
