//! Paints a page.

use std::ops::Range;
use std::time::Duration;

use gpui::{
    App, BorderStyle, Bounds, ContentMask, DevicePixels, FillOptions, FillRule, Hsla, PathBuilder,
    PathStyle, Pixels, Point, TransformationMatrix, Window, fill, outline, point, px, quad, size,
    white,
};
use paseo_content::markdown::Admonition;
use paseo_content::markdown::copy::Spot;

use super::blocks::Bullet;
use super::blocks::Figure;
use super::formula::{self, Mark, Step};
use super::page::{Area, Corners, Page, Placed, PlacedFormula, PlacedPicture, SetText, Shape};
use super::passage::{Line, Stretch};
use super::picture::{Picture, Pictures};
use super::style::{Marking, PICTURE_RADIUS, Style};
use crate::color::Color;

/// Everything that a picture of a page depends on.
pub(crate) struct Painter<'a> {
    pub origin: Point<Pixels>,
    pub page: &'a Page,
    pub style: &'a Style,
    /// How far each wide table is scrolled.
    pub scrolls: &'a [f32],
    pub selected: Option<Range<Spot>>,
    pub marking: Marking,
    /// What somebody looked for.
    pub found: Option<Range<Spot>>,
    /// The link that the mouse is on.
    pub hovered: Option<usize>,
    pub figures: &'a [Figure],
    pub pictures: &'a Pictures,
    /// How long moving pictures have been seen.
    pub elapsed: Duration,
}

impl Painter<'_> {
    pub fn paint(&self, window: &mut Window, cx: &App) {
        self.part(None, window, cx);
        for (at, scrolled) in self.page.scrolled.iter().enumerate() {
            let mask = ContentMask {
                bounds: scrolled.area.bounds() + self.origin,
            };
            let moved = Painter {
                origin: self.origin - point(px(Page::scroll(self.scrolls, Some(at))), px(0.)),
                selected: self.selected.clone(),
                found: self.found.clone(),
                ..*self
            };
            window.with_content_mask(Some(mask), |window| moved.part(Some(at), window, cx));
        }
    }

    /// Paints a wide table, or everything that is in none.
    fn part(&self, part: Option<usize>, window: &mut Window, cx: &App) {
        let shapes: Vec<_> = items(&self.page.shapes, part).collect();
        let texts: Vec<_> = items(&self.page.texts, part).collect();
        // Within a layer, what is cut would be painted over all others.
        let is_cut = |shape: &Shape| matches!(shape, Shape::Cut { .. });
        for shapes in shapes.chunk_by(|a, b| !is_cut(a) || is_cut(b)) {
            window.paint_layer(|window| {
                for shape in shapes {
                    self.shape(shape, window, cx);
                }
            });
        }
        window.paint_layer(|window| {
            for text in &texts {
                self.frames(text, window);
            }
        });
        for (marked, marking) in [
            (&self.found, self.style.found),
            (&self.selected, self.marking),
        ] {
            if let Some(marked) = marked {
                window.paint_layer(|window| {
                    for text in texts.iter().filter(|text| !text.is_marker) {
                        self.marks(text, marked, marking.ground, window);
                    }
                });
            }
        }
        let formulas: Vec<_> = items(&self.page.formulas, part).collect();
        window.paint_layer(|window| {
            for formula in &formulas {
                if self.is_selected(formula.origin) {
                    self.fill(
                        formula.area,
                        self.marking.ground,
                        Corners::default(),
                        window,
                    );
                }
            }
        });
        window.paint_layer(|window| {
            for text in &texts {
                self.text(text, window);
            }
        });
        self.formulas(&formulas, window);
        window.paint_layer(|window| {
            for text in &texts {
                self.strikes(text, window);
                if let Some(link) = self.hovered {
                    self.underline(text, link, window);
                }
            }
            for checkbox in items(&self.page.checkboxes, part) {
                self.checkbox(checkbox.area, checkbox.is_checked, window);
            }
        });
        window.paint_layer(|window| {
            for picture in items(&self.page.pictures, part) {
                self.picture(picture, window, cx);
            }
        });
        window.paint_layer(|window| {
            for picture in items(&self.page.pictures, part) {
                if self.is_selected(picture.origin) {
                    self.fill(
                        picture.area,
                        self.marking.ground,
                        Corners::default(),
                        window,
                    );
                }
            }
        });
    }

    /// The ground of what is marked of a text.
    fn marks(&self, text: &SetText, marked: &Range<Spot>, ground: Hsla, window: &mut Window) {
        let passage = &text.passage;
        let range = passage.place_of(marked.start)..passage.place_of(marked.end);
        let goes_on = marked.start < passage.end() && marked.end > passage.end();
        if range.is_empty() && !goes_on {
            return;
        }
        for line in &text.lines {
            for (start, end) in passage.marked(line, &range, goes_on, text.space) {
                let area = Area {
                    x: text.x + start,
                    y: text.y + line.top,
                    width: end - start,
                    height: line.height,
                };
                self.fill(area, ground, Corners::default(), window);
            }
        }
    }

    /// Whether a picture or a formula is, which is only a whole one.
    fn is_selected(&self, start: Spot) -> bool {
        let end = Spot { at: 1, ..start };
        let selected = self.selected.as_ref();
        selected.is_some_and(|selected| selected.start <= start && selected.end >= end)
    }

    fn formulas(&self, formulas: &[&PlacedFormula], window: &mut Window) {
        let mask = window.content_mask().bounds;
        let seen = formulas.iter().filter(|formula| {
            // Letters may reach out of it.
            let area = formula.area.bounds() + self.origin;
            area.dilate(area.size.height).intersects(&mask)
        });
        let seen: Vec<_> = seen.collect();
        // What is behind letters comes first.
        for is_ground in [true, false] {
            window.paint_layer(|window| {
                for formula in &seen {
                    let marks = formula.piece.marks.iter();
                    for mark in marks.filter(|mark| {
                        matches!(mark.shape, formula::Shape::Fill { .. }) == is_ground
                    }) {
                        self.mark(formula, mark, window);
                    }
                }
            });
        }
    }

    fn mark(&self, formula: &PlacedFormula, mark: &Mark, window: &mut Window) {
        let scale = window.scale_factor();
        let snap = |place: f32| (place * scale).round() / scale;
        let left = f32::from(self.origin.x) + formula.area.x + mark.x;
        let baseline = f32::from(self.origin.y) + formula.area.y + formula.piece.reach.above;
        let marked = self.marking.letters;
        let marked = marked.filter(|_| self.is_selected(formula.origin));
        let color = mark.color.or(marked).unwrap_or(formula.color);
        match &mark.shape {
            formula::Shape::Letter { font, letter, size } => {
                let place = point(px(left), px(snap(baseline + mark.y)));
                // A letter that can't be drawn is left out.
                let _ = window.paint_glyph(place, *font, *letter, *size, color);
            }
            formula::Shape::Line {
                width,
                thickness,
                is_dashed,
            } => {
                let thickness = (thickness * scale).floor().max(1.) / scale;
                let top = snap(baseline + mark.y - thickness / 2.);
                let line = |from: f32, to: f32| {
                    Bounds::from_corners(
                        point(px(snap(from)), px(top)),
                        point(px(snap(to)), px(top + thickness)),
                    )
                };
                let (mut from, end) = (left, left + width);
                let dash = if *is_dashed { 3. * thickness } else { *width };
                while from < end {
                    let to = (from + dash).min(end);
                    window.paint_quad(fill(line(from, to), color));
                    from = to + dash.max(thickness);
                }
            }
            formula::Shape::Fill { width, height } => {
                // Browsers make borders thinner, down to whole pixels of the screen.
                let length = |length: f32| {
                    let pixels = length * scale;
                    if pixels < 4. {
                        pixels.floor().max(1.) / scale
                    } else {
                        length
                    }
                };
                let (right, bottom) = (left + width, baseline + mark.y + height);
                let area = size(length(*width), length(*height));
                let bounds = Bounds::from_corners(
                    point(px(snap(right - area.width)), px(snap(bottom - area.height))),
                    point(px(snap(right)), px(snap(bottom))),
                );
                window.paint_quad(fill(bounds, color));
            }
            formula::Shape::Path(steps) => {
                let style = PathStyle::Fill(FillOptions {
                    fill_rule: FillRule::NonZero,
                });
                let from = [left, snap(baseline + mark.y)];
                path(
                    PathBuilder::fill().with_style(style),
                    from,
                    steps,
                    color,
                    window,
                );
            }
            formula::Shape::Strokes(steps, thickness) => {
                let from = [left, snap(baseline + mark.y)];
                path(
                    PathBuilder::stroke(px(*thickness)),
                    from,
                    steps,
                    color,
                    window,
                );
            }
        }
    }

    fn picture(&self, picture: &PlacedPicture, window: &mut Window, cx: &App) {
        let source = &self.figures[picture.figure].source;
        let picture_there = self.pictures.get(source).unwrap_or(&Picture::Pending);
        let Some(bitmap) = picture_there.bitmap(cx) else {
            return;
        };
        let scale = window.scale_factor();
        let area = picture.area;
        let (inner, radius) = if picture.is_inline {
            (area, 0.)
        } else {
            let width = area.width.min(area.height * bitmap.aspect());
            let height = area.height.min(area.width / bitmap.aspect());
            let (beside, above) = ((area.width - width) / 2., (area.height - height) / 2.);
            let inner = Area {
                x: area.x + beside,
                y: area.y + above,
                width,
                height,
            };
            // The corners of the area are round, and a narrow picture does not reach them.
            let is_full = beside.max(above) < 1. / scale;
            (inner, if is_full { PICTURE_RADIUS } else { 0. })
        };
        let bounds = self.snapped(inner, scale);
        if bounds.is_empty() || !bounds.intersects(&window.content_mask().bounds) {
            return;
        }
        let pixels = bounds
            .size
            .map(|length| DevicePixels((f32::from(length) * scale).round() as i32));
        let frame = bitmap.frame(self.elapsed).map_or(0, |(frame, _)| frame);
        // One that can't be painted is left out.
        let _ = window.paint_image(
            bounds,
            bounds,
            gpui::Corners::all(px(radius)),
            bitmap.at(pixels),
            frame,
            false,
        );
    }

    fn shape(&self, shape: &Shape, window: &mut Window, cx: &App) {
        match shape {
            Shape::Fill {
                area,
                color,
                corners,
            } => self.fill(*area, *color, *corners, window),
            Shape::Cut {
                area,
                color,
                frame,
                radius,
            } => {
                self.cut(*area, *color, *frame, *radius, window);
            }
            Shape::Bullet { shape, area, color } => {
                let round = Corners::all(area.width / 2.);
                match shape {
                    Bullet::Disc => self.fill(*area, *color, round, window),
                    Bullet::Square => self.fill(*area, *color, Corners::default(), window),
                    Bullet::Circle => {
                        // The middle of its line is on the edge.
                        let line = px(1. / window.scale_factor());
                        let bounds = self.snapped(*area, window.scale_factor()).dilate(line / 2.);
                        window.paint_quad(
                            outline(bounds, *color, BorderStyle::Solid)
                                .border_widths(line)
                                .corner_radii(bounds.size.width / 2.),
                        );
                    }
                }
            }
            Shape::Icon { kind, area, color } => {
                let (name, data) = admonition_icon(*kind);
                // One that can't be drawn is left out.
                let _ = window.paint_svg(
                    area.bounds() + self.origin,
                    name.into(),
                    Some(data),
                    TransformationMatrix::default(),
                    *color,
                    cx,
                );
            }
        }
    }

    /// Fills whole pixels, as a browser does.
    fn fill(&self, area: Area, color: Hsla, corners: Corners, window: &mut Window) {
        let bounds = self.snapped(area, window.scale_factor());
        let corners = gpui::Corners {
            top_left: px(corners.top_left),
            top_right: px(corners.top_right),
            bottom_right: px(corners.bottom_right),
            bottom_left: px(corners.bottom_left),
        };
        window.paint_quad(fill(bounds, color).corner_radii(corners));
    }

    /// Fills the part of an area that is in a round frame.
    fn cut(&self, area: Area, color: Hsla, frame: Area, radius: f32, window: &mut Window) {
        let scale = window.scale_factor();
        let area = self.snapped(area, scale);
        let frame = self.snapped(frame, scale);
        // How far the frame's side is from its edge at a certain height.
        let inset = |y: Pixels| {
            let far = radius - f32::from((y - frame.top()).min(frame.bottom() - y));
            let far = far.clamp(0., radius);
            px(radius - (radius * radius - far * far).sqrt())
        };
        let mut heights = vec![area.top(), area.bottom()];
        for step in 0..=16 {
            let turn = std::f32::consts::FRAC_PI_2 * step as f32 / 16.;
            let from_edge = px(radius * (1. - turn.cos()));
            heights.extend([frame.top() + from_edge, frame.bottom() - from_edge]);
        }
        heights.retain(|y| (area.top()..=area.bottom()).contains(y));
        heights.sort_by(|a, b| a.partial_cmp(b).expect("places are numbers"));
        heights.dedup();
        let left = |y| area.left().max(frame.left() + inset(y)).min(area.right());
        let right = |y| area.right().min(frame.right() - inset(y)).max(area.left());
        let corners: Vec<_> = heights
            .iter()
            .map(|y| point(left(*y), *y))
            .chain(heights.iter().rev().map(|y| point(right(*y), *y)))
            .collect();
        let mut path = PathBuilder::fill();
        path.add_polygon(&corners, true);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }

    fn snapped(&self, area: Area, scale: f32) -> Bounds<Pixels> {
        let bounds = area.bounds() + self.origin;
        let snap = |place: Pixels| px((f32::from(place) * scale).round() / scale);
        Bounds::from_corners(bounds.origin.map(snap), bounds.bottom_right().map(snap))
    }

    /// The boxes of inline code.
    fn frames(&self, text: &SetText, window: &mut Window) {
        let passage = &text.passage;
        for (range, frame) in &passage.frames {
            let first = text
                .lines
                .partition_point(|line| line.range.end <= range.start);
            for line in text.lines[first..]
                .iter()
                .take_while(|line| line.range.start < range.end)
            {
                let start = line.range.start.max(range.start);
                let end = line.text_end.min(range.end);
                if start >= end {
                    continue;
                }
                let Some(stretch) = passage.stretches_in(start..end).next() else {
                    continue;
                };
                let left = text.x + line.x + passage.x(start) - passage.x(line.range.start);
                let area = Area {
                    x: left,
                    y: text.y + line.baseline - stretch.reach.above - frame.above,
                    width: passage.x(end) - passage.x(start),
                    height: stretch.reach.above + stretch.reach.below + 2. * frame.above,
                };
                let round = |is_edge: bool| if is_edge { frame.radius } else { 0. };
                let (left, right) = (round(start == range.start), round(end == range.end));
                let corners = Corners {
                    top_left: left,
                    top_right: right,
                    bottom_right: right,
                    bottom_left: left,
                };
                self.fill(area, frame.color, corners, window);
            }
        }
    }

    fn text(&self, text: &SetText, window: &mut Window) {
        let mask = window.content_mask().bounds;
        let top = f32::from(mask.top() - self.origin.y) - text.y;
        let bottom = f32::from(mask.bottom() - self.origin.y) - text.y;
        // Letters may reach out of their line.
        let first = text
            .lines
            .partition_point(|line| line.top + 2. * line.height < top);
        for line in &text.lines[first..] {
            if line.top - line.height > bottom {
                break;
            }
            for stretch in text.passage.stretches_in(line.range.clone()) {
                self.letters(text, line, stretch, window);
            }
        }
    }

    fn letters(&self, text: &SetText, line: &Line, stretch: &Stretch, window: &mut Window) {
        let passage = &text.passage;
        let scale = window.scale_factor();
        let line_x = text.x + line.x - passage.x(line.range.start) + stretch.x;
        let baseline = f32::from(self.origin.y) + text.y + line.baseline;
        let baseline = px((baseline * scale).round() / scale);
        let start = line.range.start.max(stretch.range.start) - stretch.range.start;
        let end = line.range.end.min(stretch.range.end) - stretch.range.start;
        let size = stretch.glyphs.font_size;
        let marked = [
            self.selected.as_ref().zip(self.marking.letters),
            self.found.as_ref().zip(self.style.found.letters),
        ];
        let marked = marked.map(|marked| {
            let (marked, color) = marked.filter(|_| !text.is_marker)?;
            let range = passage.place_of(marked.start)..passage.place_of(marked.end);
            Some((range, color))
        });
        for run in &stretch.glyphs.runs {
            let glyphs = run.glyphs.iter();
            for glyph in glyphs.skip_while(|glyph| glyph.index < start) {
                if glyph.index >= end {
                    break;
                }
                let at = stretch.range.start + glyph.index;
                let mut marked = marked.iter().flatten();
                let color = match marked.find(|(range, _)| range.contains(&at)) {
                    Some((_, color)) => *color,
                    None => passage.look(at).color,
                };
                let x = self.origin.x + px(line_x) + glyph.position.x;
                let place = point(x, baseline + glyph.position.y);
                // A letter that can't be drawn is left out.
                let _ = if glyph.is_emoji {
                    window.paint_emoji(place, run.font_id, glyph.id, size)
                } else {
                    window.paint_glyph(place, run.font_id, glyph.id, size, color)
                };
            }
        }
    }

    /// The lines through what was struck out.
    fn strikes(&self, text: &SetText, window: &mut Window) {
        let scale = window.scale_factor();
        for line in &text.lines {
            for (part, look) in text.passage.looks_in(line.range.start..line.text_end) {
                let Some(color) = look.strike else { continue };
                for stretch in text.passage.stretches_in(part.clone()) {
                    let (ascent, thickness) =
                        (stretch.reach.above * scale, thickness(stretch, scale));
                    let top = (2. * ascent / 3.).floor() - (thickness / 2.).floor();
                    let area = self.rule(text, line, stretch, &part, (top, thickness), scale);
                    window.paint_quad(fill(area, color));
                }
            }
        }
    }

    /// The line under a link, with gaps where letters reach down to it.
    fn underline(&self, text: &SetText, link: usize, window: &mut Window) {
        let scale = window.scale_factor();
        for line in &text.lines {
            for (part, look) in text.passage.looks_in(line.range.start..line.text_end) {
                if look.link != Some(link) {
                    continue;
                }
                for stretch in text.passage.stretches_in(part.clone()) {
                    let thickness = thickness(stretch, scale);
                    let gap = (thickness / 2.).ceil().max(1.);
                    let top = stretch.reach.above * scale + gap;
                    let area = self.rule(text, line, stretch, &part, (top, thickness), scale);
                    let left =
                        self.origin.x + px(text.x + line.x - text.passage.x(line.range.start));
                    let range =
                        part.start.max(stretch.range.start)..part.end.min(stretch.range.end);
                    let mut start = area.left();
                    for ink in ink_below(stretch, &text.passage.text, range, gap / scale, window) {
                        let around = px(thickness / scale);
                        let (from, to) = (left + ink.start - around, left + ink.end + around);
                        if from > start {
                            let end = from.min(area.right());
                            let piece = Bounds::from_corners(
                                point(start, area.top()),
                                point(end, area.bottom()),
                            );
                            window.paint_quad(fill(piece, look.color));
                        }
                        start = start.max(to);
                    }
                    if start < area.right() {
                        let piece =
                            Bounds::from_corners(point(start, area.top()), area.bottom_right());
                        window.paint_quad(fill(piece, look.color));
                    }
                }
            }
        }
    }

    /// A line along a part of a stretch, some pixels below the top of its letters.
    fn rule(
        &self,
        text: &SetText,
        line: &Line,
        stretch: &Stretch,
        part: &Range<usize>,
        (top, thickness): (f32, f32),
        scale: f32,
    ) -> Bounds<Pixels> {
        let left = text.x + line.x - text.passage.x(line.range.start);
        let start = text.passage.letter_x(part.start.max(stretch.range.start));
        let end = if part.end >= stretch.range.end {
            stretch.x + f32::from(stretch.glyphs.width)
        } else {
            text.passage.letter_x(part.end)
        };
        let letters = f32::from(self.origin.y) + text.y + line.baseline - stretch.reach.above;
        let origin = point(
            self.origin.x + px(left + start),
            px(((letters * scale).round() + top) / scale),
        );
        Bounds::new(origin, size(px(end - start), px(thickness / scale)))
    }

    /// A checkbox as Chromium draws it.
    fn checkbox(&self, area: Area, is_checked: bool, window: &mut Window) {
        let bounds = self.snapped(area, window.scale_factor());
        let radius = px(2.);
        if !is_checked {
            let edge = Hsla::from(Color::hex(0x767676));
            window.paint_quad(quad(
                bounds,
                radius,
                white(),
                px(1.),
                edge,
                BorderStyle::Solid,
            ));
            return;
        }
        window.paint_quad(fill(bounds, self.style.accent).corner_radii(radius));
        // The mark is a bent line, 0.16 of the box wide, whose corners these are.
        let corners = [
            (0.143, 0.557),
            (0.257, 0.443),
            (0.394, 0.580),
            (0.737, 0.150),
            (0.863, 0.250),
            (0.409, 0.823),
        ];
        let place = |(x, y): (f32, f32)| {
            bounds.origin + point(bounds.size.width * x, bounds.size.height * y)
        };
        let mut mark = PathBuilder::fill();
        mark.add_polygon(&corners.map(place), true);
        if let Ok(mark) = mark.build() {
            window.paint_path(mark, self.style.check);
        }
    }
}

/// How thick a line along the letters is, in pixels.
fn thickness(stretch: &Stretch, scale: f32) -> f32 {
    (stretch.face.size * scale / 10.).max(1.).round()
}

fn admonition_icon(kind: Admonition) -> (&'static str, &'static [u8]) {
    macro_rules! icon {
        ($name:literal) => {
            (
                $name,
                include_bytes!(concat!("../../assets/icons/admonitions/", $name, ".svg")),
            )
        };
    }
    match kind {
        Admonition::Note => icon!("note"),
        Admonition::Tip => icon!("tip"),
        Admonition::Important => icon!("important"),
        Admonition::Warning => icon!("warning"),
        Admonition::Caution => icon!("caution"),
    }
}

fn items<T>(all: &[Placed<T>], part: Option<usize>) -> impl Iterator<Item = &T> {
    all.iter()
        .filter(move |placed| placed.scrolled == part)
        .map(|placed| &placed.item)
}

/// Where letters reach further below their line than `depth`, in order. GPUI tells only how large a letter is, so
/// which side of it reaches down is known here for the common ones.
fn ink_below(
    stretch: &Stretch,
    text: &str,
    range: Range<usize>,
    depth: f32,
    window: &Window,
) -> Vec<Range<Pixels>> {
    let size = stretch.glyphs.font_size;
    let mut found = Vec::new();
    for run in &stretch.glyphs.runs {
        for glyph in &run.glyphs {
            let at = stretch.range.start + glyph.index;
            if !range.contains(&at) {
                continue;
            }
            let Some(letter) = text[at..].chars().next() else {
                continue;
            };
            let Ok(bounds) = window
                .text_system()
                .typographic_bounds(run.font_id, size, letter)
            else {
                continue;
            };
            // Here up is positive.
            if f32::from(bounds.origin.y) >= -depth {
                continue;
            }
            let stem = size * 0.09;
            let (left, right) = (bounds.left(), bounds.right());
            let (left, right) = match letter {
                'p' => (left, left + stem),
                'q' => (right - stem, right),
                'y' => (left, left + (right - left) * 0.5),
                _ => (left, right),
            };
            let x = px(stretch.x) + glyph.position.x;
            found.push(x + left..x + right);
        }
    }
    found.sort_by(|a, b| a.start.partial_cmp(&b.start).expect("places are numbers"));
    found
}

fn path(mut path: PathBuilder, [x, y]: [f32; 2], steps: &[Step], color: Hsla, window: &mut Window) {
    let to = |place: [f32; 2]| point(px(x + place[0]), px(y + place[1]));
    for step in steps {
        match *step {
            Step::Move(end) => path.move_to(to(end)),
            Step::Line(end) => path.line_to(to(end)),
            Step::Curve([bend, end]) => path.curve_to(to(end), to(bend)),
            Step::Cubic([first, second, end]) => {
                path.cubic_bezier_to(to(end), to(first), to(second))
            }
            Step::Close => path.close(),
        }
    }
    // One that can't be drawn is left out.
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}
