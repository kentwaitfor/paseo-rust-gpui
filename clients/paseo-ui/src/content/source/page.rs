//! The part of a file that is in sight, and what the mouse does on it.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ContentMask, CursorStyle, Element, ElementId, ElementInputHandler,
    Entity, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent,
    Style as LayoutStyle, Window, div, fill, point, px, relative, rgba,
};
use paseo_content::diff::Stretch;
use paseo_content::source::Spot;
use paseo_content::source::search::Query;
use paseo_highlight::Brackets;
use paseo_vim::Pattern;

use super::super::code::Pieces;
use super::super::face::Fonts;
use super::super::glyphs;
use super::super::style::Style;
use super::{Form, Laid, Source};
use crate::scrollbar::track;
use crate::theme::ActiveTheme;

/// Between a number and the edge of its column.
const AFTER_NUMBER: f32 = 3.;
const AFTER_NUMBER_ON_PHONE: f32 = 12.;
/// How wide the caret is.
const CARET: f32 = 1.2;

/// Behind brackets that belong together, and behind others.
const PAIR: u32 = 0x328c_8252;
const NO_PAIR: u32 = 0xbb55_5544;
/// The caret of Vim's keys.
const WIDE_CARET: u32 = 0xff96_96ff;
/// How many letters a tab counts for in the original's editor.
const TAB: f64 = 4.;

/// A caret as wide as the letter that it is on.
#[derive(Clone, Copy)]
struct Wide {
    place: usize,
    /// How much of the letter it covers, from below.
    part: f32,
    /// The keys go elsewhere, so there is only a line around the letter.
    is_frame: bool,
}

/// The rows that are selected. The editor of the original draws the first one from the top of its
/// letters on, and the last one to the bottom of them.
struct Rows {
    height: f64,
    /// Where the letters are in a row, and how high they are.
    letters: (f32, f32),
    first: f64,
    last: f64,
}

impl Rows {
    /// From where to where a row is marked.
    fn marked(&self, row: f64) -> (f64, f64) {
        let above = f64::from(self.letters.0);
        let below = above + f64::from(self.letters.1);
        let same = |a: f64, b: f64| (a - b).abs() < 0.5;
        // Then the rows between them go from letters to letters, and not from row to row.
        let has_between = self.last - self.first > self.height * 1.5;
        let next = row + self.height;
        let top = if same(row, self.first) || has_between && same(row, self.last) {
            row + above
        } else if has_between && same(row, self.first + self.height) {
            self.first + below
        } else {
            row
        };
        let bottom = if same(row, self.last) || has_between && same(row, self.first) {
            row + below
        } else if has_between && same(next, self.last) {
            next + above
        } else {
            next
        };
        (top, bottom)
    }
}

pub(super) struct Page {
    source: Entity<Source>,
    style: Style,
}

impl Page {
    pub fn new(source: Entity<Source>, style: Style) -> Self {
        Self { source, style }
    }

    fn with_fonts<T>(&self, window: &mut Window, work: impl FnOnce(&Fonts, &mut Window) -> T) -> T {
        let system = window.text_system().clone();
        let fonts = Fonts {
            system: &system,
            ui: &self.style.choices.ui,
            mono: &self.style.choices.mono,
            scale: window.scale_factor(),
        };
        work(&fonts, window)
    }

    fn scrollbar(&self, cx: &App) -> Option<AnyElement> {
        let source = self.source.read(cx);
        let bar = source.bar()?;
        let there = self.source.clone();
        let grab = bar.draw(source.bar_held.is_some(), cx.theme());
        let grab = grab.on_mouse_down(MouseButton::Left, move |event, _, cx| {
            cx.stop_propagation();
            there.update(cx, |source, cx| {
                source.bar_held = Some((event.position.y, px(source.scroll as f32)));
                cx.notify();
            });
        });
        let bar = div().size_full().relative().child(track().child(grab));
        Some(bar.into_any_element())
    }
}

impl Element for Page {
    type RequestLayoutState = ();
    type PrepaintState = (Hitbox, Option<AnyElement>);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut layout = LayoutStyle::default();
        layout.size.width = relative(1.).into();
        layout.size.height = relative(1.).into();
        (window.request_layout(layout, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        self.with_fonts(window, |fonts, _| {
            self.source.update(cx, |source, cx| {
                source.origin = bounds.origin;
                source.settle(bounds.size, &self.style, fonts);
                source.mark_brackets(cx);
            });
        });
        let mut bar = self.scrollbar(cx);
        if let Some(bar) = &mut bar {
            bar.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
        }
        (hitbox, bar)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        (hitbox, bar): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let source = self.source.read(cx);
            if let Some(laid) = &source.laid {
                let colors = &cx.theme().colors;
                let lines = [colors.border.into(), colors.terminal.cursor.into()];
                self.with_fonts(window, |fonts, window| {
                    let painter = Painter::new(bounds, source, laid, &self.style, lines, fonts);
                    painter.paint(window);
                });
            }
        });
        if let Some(bar) = bar {
            bar.paint(window, cx);
        }
        window.set_cursor_style(CursorStyle::IBeam, hitbox);
        let source = self.source.read(cx);
        if source.is_editable {
            let focus = source.focus.clone();
            let handler = ElementInputHandler::new(bounds, self.source.clone());
            window.handle_input(&focus, handler, cx);
        }
        self.listen(bounds, hitbox, window);
    }
}

impl Page {
    fn listen(&self, bounds: Bounds<Pixels>, hitbox: &Hitbox, window: &mut Window) {
        let (source, page) = (self.source.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() && event.button == MouseButton::Left && page.is_hovered(window) {
                let at = event.position - bounds.origin;
                source.update(cx, |source, cx| source.press(event, at, window, cx));
            }
        });
        let source = self.source.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if !phase.capture() {
                return;
            }
            source.update(cx, |source, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    source.drag = None;
                }
                if let (Some((from, scroll)), Some(bar)) = (source.bar_held, source.bar()) {
                    let to = bar.offset_after(scroll, event.position.y - from);
                    source.scroll_to(to.into(), source.sideways, cx);
                } else if source.drag.is_some() {
                    source.drag_mouse(event.position - bounds.origin, cx);
                }
            });
        });
        let source = self.source.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture() && event.button == MouseButton::Left {
                source.update(cx, |source, cx| {
                    source.drag = None;
                    if source.bar_held.take().is_some() {
                        cx.notify();
                    }
                });
            }
        });
        let (source, page) = (self.source.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase.bubble()
                && page.should_handle_scroll(window)
                && source.update(cx, |source, cx| source.wheel(event, window, cx))
            {
                cx.stop_propagation();
            }
        });
    }
}

struct Painter<'a> {
    bounds: Bounds<Pixels>,
    laid: &'a Laid,
    form: Form,
    indent: f32,
    colors: &'a [Pieces],
    selected: Option<Range<usize>>,
    /// What is marked, because the person looks for it.
    marked: Option<&'a Query>,
    brackets: Option<&'a Brackets>,
    composing: Option<Range<usize>>,
    /// What Vim looks for.
    searched: Option<&'a Pattern>,
    /// Where the caret is, while it can be seen.
    caret: Option<Spot>,
    wide: Option<Wide>,
    cursor: Hsla,
    /// How far the page is scrolled, in whole pixels.
    scroll: f64,
    sideways: f64,
    style: &'a Style,
    border: Hsla,
    fonts: &'a Fonts<'a>,
}

impl<'a> Painter<'a> {
    fn new(
        bounds: Bounds<Pixels>,
        source: &'a Source,
        laid: &'a Laid,
        style: &'a Style,
        [border, cursor]: [Hsla; 2],
        fonts: &'a Fonts<'a>,
    ) -> Self {
        // Otherwise lines would be between pixels.
        let scale = f64::from(fonts.scale);
        let whole = |length: f64| (length * scale).round() / scale;
        let is_lit = source.blink.is_some() && source.is_caret_lit;
        let wide = source.wide_caret();
        Self {
            bounds,
            laid,
            form: source.form,
            indent: source.indent(),
            colors: &source.colors,
            selected: Some(source.buffer.selection().range()).filter(|range| !range.is_empty()),
            marked: source.finding.marked(),
            brackets: source.coding.marked(),
            composing: source.buffer.composing(),
            searched: source.keys.marked(),
            caret: is_lit.then(|| source.spot()).filter(|_| wide.is_none()),
            wide: wide
                .map(|(place, part)| Wide {
                    place,
                    part,
                    is_frame: !source.has_focus,
                })
                .filter(|wide| wide.is_frame || is_lit),
            cursor,
            scroll: whole(source.scroll),
            sideways: whole(source.sideways),
            style,
            border,
            fonts,
        }
    }

    fn paint(&self, window: &mut Window) {
        let seen = Stretch {
            top: self.scroll,
            height: self.bounds.size.height.into(),
        };
        let lines = self.laid.document.lines_in(seen);
        let left = self.bounds.left() + px(self.laid.gutter);
        let inner =
            Bounds::from_corners(point(left, self.bounds.top()), self.bounds.bottom_right());
        window.with_content_mask(Some(ContentMask { bounds: inner }), |window| {
            window.paint_layer(|window| {
                self.marks(lines.clone(), window);
                self.matches(lines.clone(), window);
                self.searched(lines.clone(), window);
                self.brackets(lines.clone(), window);
            });
            window.paint_layer(|window| {
                for line in lines.clone() {
                    self.line(line, seen, window);
                }
            });
            window.paint_layer(|window| {
                self.unfinished(lines.clone(), window);
                self.caret(window);
                self.wide_caret(window);
            });
        });
        window.paint_layer(|window| {
            if let Form::Editor { .. } = self.form {
                let x = self.laid.gutter - 1.;
                let line = [x, f32::from(self.bounds.top()), 1.];
                self.fill(line, f32::from(self.bounds.bottom()), self.border, window);
            }
        });
        if self.form != Form::Plain {
            window.paint_layer(|window| {
                for line in lines {
                    self.number(line, window);
                }
            });
        }
    }

    fn y(&self, y: f64) -> f32 {
        f32::from(self.bounds.top()) + (y - self.scroll) as f32
    }

    /// Where the text of the lines starts, in the view.
    fn left(&self) -> f32 {
        self.laid.gutter + self.indent - self.sideways as f32
    }

    /// Fills whole pixels.
    fn fill(&self, [x, top, width]: [f32; 3], bottom: f32, color: Hsla, window: &mut Window) {
        let scale = window.scale_factor();
        let snap = |place: f32| px((place * scale).round() / scale);
        let x = x + f32::from(self.bounds.left());
        let from = point(snap(x), snap(top));
        let to = point(snap(x + width), snap(bottom));
        window.paint_quad(fill(Bounds::from_corners(from, to), color));
    }

    /// A line below says that an input method is not done with it.
    fn unfinished(&self, lines: Range<usize>, window: &mut Window) {
        let Some(composing) = &self.composing else {
            return;
        };
        let (top, height) = self.letters();
        for mark in self.laid.document.marks(composing, lines) {
            let from = self.left() + mark.from as f32;
            let end = f32::from(self.bounds.size.width) - super::AFTER;
            let to = mark.to.map_or(end, |to| self.left() + to as f32);
            let bottom = self.y(mark.y) + top + height;
            let area = [from, bottom - 1., (to - from).max(0.)];
            self.fill(area, bottom, self.style.foreground, window);
        }
    }

    fn caret(&self, window: &mut Window) {
        let Some(spot) = self.caret else { return };
        let (x, y) = self.laid.document.position(spot);
        let (top, height) = self.letters();
        let top = self.y(y) + top;
        let left = self.left() + x as f32 - CARET / 2.;
        // A browser draws a border as wide as whole pixels that fit into it.
        let scale = window.scale_factor();
        let width = (CARET * scale).floor().max(1.) / scale;
        self.fill([left, top, width], top + height, self.cursor, window);
    }

    /// It covers the letter, and draws it anew.
    fn wide_caret(&self, window: &mut Window) {
        let Some(Wide {
            place,
            part,
            is_frame,
        }) = self.wide
        else {
            return;
        };
        let document = &self.laid.document;
        let text = document.text();
        let face = self.style.code_face();
        let letter = text.whole()[place..].chars().next();
        let letter = letter.filter(|letter| *letter != '\n');
        let (mut x, y) = document.position(Spot::at(place));
        let shown = match letter {
            Some(letter) if letter != '\t' => letter.to_string(),
            _ => " ".to_owned(),
        };
        if letter == Some('\t') {
            // Only the last of its columns.
            let end = document.position(Spot {
                place: place + 1,
                ends_row: true,
            });
            x = end.0 - (end.0 - x) / TAB;
        }
        let shaped = self.fonts.shape(&shown, face);
        let (above, high) = self.letters();
        let left = self.left() + x as f32;
        let bottom = self.y(y) + above + high;
        let area = [left, bottom - high * part, f32::from(shaped.width)];
        let color = rgba(WIDE_CARET).into();
        if is_frame {
            self.frame(area, bottom, color, window);
            return;
        }
        self.fill(area, bottom, color, window);
        if part < 1. {
            return;
        }
        let line = text.line_at(place);
        let at = place - text.range(line).start;
        let pieces = self.colors(line);
        let piece = pieces.partition_point(|(end, _)| *end <= at);
        let color = pieces
            .get(piece)
            .map_or(self.style.foreground, |(_, color)| *color);
        let height = document.setting().line_height;
        let reach = self.fonts.reach(face);
        let reach = reach.in_line(height as f32, self.fonts.scale);
        let start = point(self.bounds.left() + px(left), px(self.y(y) + reach.above));
        glyphs::paint(&shaped, start, |_| color, window);
    }

    /// Where the letters of a row are, from its top, and how high they are.
    fn letters(&self) -> (f32, f32) {
        let row = self.laid.document.setting().line_height as f32;
        self.fonts.letters(self.style.code_face(), row)
    }

    fn marks(&self, lines: Range<usize>, window: &mut Window) {
        let Some(selected) = &self.selected else {
            return;
        };
        let document = &self.laid.document;
        let spot = |place, ends_row| document.position(Spot { place, ends_row }).1;
        let rows = Rows {
            height: document.setting().line_height,
            letters: match self.form {
                Form::Editor { .. } => self.letters(),
                Form::Plain | Form::Phone => (0., document.setting().line_height as f32),
            },
            first: spot(selected.start, false),
            last: spot(selected.end, true),
        };
        for mark in document.marks(selected, lines) {
            let from = self.left() + mark.from as f32;
            let end = f32::from(self.bounds.size.width) - super::AFTER;
            let to = mark.to.map_or(end, |to| self.left() + to as f32);
            let (top, bottom) = rows.marked(mark.y);
            let area = [from, self.y(top), (to - from).max(0.)];
            let bottom = self.y(bottom);
            self.fill(area, bottom, self.style.selected.ground, window);
        }
    }

    fn matches(&self, lines: Range<usize>, window: &mut Window) {
        let Some(query) = self.marked.filter(|_| !lines.is_empty()) else {
            return;
        };
        let document = &self.laid.document;
        let text = document.text();
        let shown = text.range(lines.start).start..text.range(lines.end - 1).end;
        for found in query.matches(text, shown) {
            let is_chosen = self.selected.as_ref() == Some(&found.range);
            self.mark(&found.range, self.style.selected.ground, is_chosen, window);
        }
    }

    fn searched(&self, lines: Range<usize>, window: &mut Window) {
        let Some(pattern) = self.searched.filter(|_| !lines.is_empty()) else {
            return;
        };
        let Ok(search) = pattern.search() else {
            return;
        };
        let text = self.laid.document.text();
        let shown = text.range(lines.start).start..text.range(lines.end - 1).end;
        for found in search.over(text.whole(), shown) {
            self.mark(&found.range, self.style.selected.ground, false, window);
        }
    }

    fn brackets(&self, lines: Range<usize>, window: &mut Window) {
        let Some(Brackets {
            near,
            other,
            is_pair,
        }) = self.brackets
        else {
            return;
        };
        let color = rgba(if *is_pair { PAIR } else { NO_PAIR });
        for range in std::iter::once(near).chain(other) {
            if lines.contains(&self.laid.document.text().line_at(range.start)) {
                self.mark(range, color.into(), false, window);
            }
        }
    }

    /// Fills what is behind the letters of a part.
    fn mark(&self, range: &Range<usize>, color: Hsla, is_framed: bool, window: &mut Window) {
        let document = &self.laid.document;
        let text = document.text();
        let (above, high) = self.letters();
        let lines = text.line_at(range.start)..text.line_at(range.end) + 1;
        for mark in document.marks(range, lines) {
            let from = self.left() + mark.from as f32;
            let to = mark.to.map_or(from, |to| self.left() + to as f32);
            let top = self.y(mark.y) + above;
            let area = [from, top, to - from];
            self.fill(area, top + high, color, window);
            if is_framed {
                self.frame(area, top + high, self.cursor, window);
            }
        }
    }

    /// A line around an area.
    fn frame(&self, [x, top, width]: [f32; 3], bottom: f32, color: Hsla, window: &mut Window) {
        let (left, right) = (x - 1., x + width);
        for (area, bottom) in [
            ([left, top - 1., width + 2.], top),
            ([left, bottom, width + 2.], bottom + 1.),
            ([left, top, 1.], bottom),
            ([right, top, 1.], bottom),
        ] {
            self.fill(area, bottom, color, window);
        }
    }

    fn line(&self, line: usize, seen: Stretch, window: &mut Window) {
        let document = &self.laid.document;
        let face = self.style.code_face();
        let height = document.setting().line_height;
        let reach = self
            .fonts
            .reach(face)
            .in_line(height as f32, self.fonts.scale);
        let colors = self.colors(line);
        for part in document.placed(line) {
            let top = document.top(line) + part.y;
            if top + height < seen.top || top > seen.top + seen.height {
                continue;
            }
            let fragment = &part.fragment;
            let color = |glyph: usize| {
                let letter = fragment
                    .letters
                    .partition_point(|letter| letter.shown <= glyph);
                let place = fragment.letters[letter.saturating_sub(1)].start;
                let piece = colors.partition_point(|(end, _)| *end <= place);
                colors
                    .get(piece)
                    .map_or(self.style.foreground, |(_, color)| *color)
            };
            let x = self.bounds.left() + px(self.left() + part.x as f32);
            let start = point(x, px(self.y(top) + reach.above));
            glyphs::paint(
                &self.fonts.shape(&fragment.text, face),
                start,
                color,
                window,
            );
        }
    }

    /// The colors of a line, each up to a certain place.
    fn colors(&self, line: usize) -> Vec<(usize, Hsla)> {
        let mut end = 0;
        let pieces = self.colors.get(line).into_iter().flatten();
        let pieces = pieces.map(|(length, styles)| {
            end += length;
            (end, self.style.code_color(styles.as_ref()))
        });
        pieces.collect()
    }

    fn number(&self, line: usize, window: &mut Window) {
        let document = &self.laid.document;
        let face = self.style.code_face();
        let number = self.fonts.shape(&(line + 1).to_string(), face);
        let reach = self.fonts.reach(face);
        let (after, above) = match self.form {
            Form::Phone => (AFTER_NUMBER_ON_PHONE, reach.above),
            _ => {
                let height = document.setting().line_height as f32;
                let reach = reach.in_line(height, self.fonts.scale);
                (AFTER_NUMBER + 1., reach.above)
            }
        };
        let x = px(self.laid.gutter - after) - number.width;
        let start = point(
            self.bounds.left() + x,
            px(self.y(document.top(line)) + above),
        );
        glyphs::paint(&number, start, |_| self.style.muted, window);
    }
}

#[cfg(test)]
mod tests {
    use super::Rows;

    #[test]
    fn selected_rows_are_marked_without_gaps() {
        let marked = |count: usize| {
            let rows = Rows {
                height: 20.,
                letters: (3., 14.),
                first: 100.,
                last: 80. + 20. * count as f64,
            };
            (0..count)
                .map(|row| rows.marked(100. + 20. * row as f64))
                .collect::<Vec<_>>()
        };
        assert_eq!(marked(1), [(103., 117.)]);
        assert_eq!(marked(2), [(103., 120.), (120., 137.)]);
        assert_eq!(marked(3), [(103., 117.), (117., 143.), (143., 157.)]);
        let four = marked(4);
        assert_eq!(four[1..], [(117., 140.), (140., 163.), (163., 177.)]);
    }
}
