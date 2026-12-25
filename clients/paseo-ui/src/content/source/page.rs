//! The part of a file that is in sight, and what the mouse does on it.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ContentMask, CursorStyle, Element, ElementId, Entity, GlobalElementId,
    Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent, Style as LayoutStyle, Window, div, fill,
    point, px, relative,
};
use paseo_content::diff::Stretch;

use super::super::code::Pieces;
use super::super::face::Fonts;
use super::super::glyphs;
use super::super::style::Style;
use super::{Form, Held, Laid, Source};
use crate::scrollbar::track;
use crate::theme::ActiveTheme;

/// Between a number and the edge of its column.
const AFTER_NUMBER: f32 = 3.;
const AFTER_NUMBER_ON_PHONE: f32 = 12.;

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
            self.source.update(cx, |source, _| {
                source.settle(bounds.size, &self.style, fonts);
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
                let border = cx.theme().colors.border.into();
                self.with_fonts(window, |fonts, window| {
                    let painter = Painter::new(bounds, source, laid, &self.style, border, fonts);
                    painter.paint(window);
                });
            }
        });
        if let Some(bar) = bar {
            bar.paint(window, cx);
        }
        window.set_cursor_style(CursorStyle::IBeam, hitbox);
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
                    source.is_dragging = false;
                }
                if let (Some((from, scroll)), Some(bar)) = (source.bar_held, source.bar()) {
                    let to = bar.offset_after(scroll, event.position.y - from);
                    source.scroll_to(to.into(), source.sideways, cx);
                } else if source.is_dragging {
                    source.drag(event.position - bounds.origin, cx);
                }
            });
        });
        let source = self.source.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture() && event.button == MouseButton::Left {
                source.update(cx, |source, cx| {
                    source.is_dragging = false;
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
        border: Hsla,
        fonts: &'a Fonts<'a>,
    ) -> Self {
        // Otherwise lines would be between pixels.
        let scale = f64::from(fonts.scale);
        let whole = |length: f64| (length * scale).round() / scale;
        Self {
            bounds,
            laid,
            form: source.form,
            indent: source.indent(),
            colors: &source.colors,
            selected: source.held.as_ref().map(Held::range),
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
            window.paint_layer(|window| self.marks(lines.clone(), window));
            window.paint_layer(|window| {
                for line in lines.clone() {
                    self.line(line, seen, window);
                }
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

    fn marks(&self, lines: Range<usize>, window: &mut Window) {
        let Some(selected) = &self.selected else {
            return;
        };
        let height = self.laid.document.setting().line_height;
        for mark in self.laid.document.marks(selected, lines) {
            let from = self.left() + mark.from as f32;
            let end = f32::from(self.bounds.size.width) - super::AFTER;
            let to = mark.to.map_or(end, |to| self.left() + to as f32);
            let area = [from, self.y(mark.y), (to - from).max(0.)];
            let bottom = self.y(mark.y + height);
            self.fill(area, bottom, self.style.selected.ground, window);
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
