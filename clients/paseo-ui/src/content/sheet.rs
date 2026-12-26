//! The element that shows a document, and what a mouse can do with it.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, CursorStyle, Element, ElementId, Entity,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, LayoutId, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent,
    Style as LayoutStyle, Window, div, point, px, relative, size,
};

use super::document::Document;
use super::markdown::{Hover, Markdown, Press, Pressable, Reached};
use super::page::{Page, PlacedPicture};
use super::paint::Painter;
use super::selection::Seen;
use super::stops::{Goal, Stop, bounds_of, paint_ring, scroll_to};
use super::style::{PICTURE_RADIUS, Style};
use crate::menu::on_long_press;
use crate::theme::ActiveTheme;

/// Between the corner of the source of a diagram and the button in it.
const DIAGRAM_BUTTON: f32 = 8.;

/// It is as wide as it can be.
pub(crate) struct Sheet {
    pub markdown: Entity<Markdown>,
    pub document: Rc<RefCell<Document>>,
    pub style: Rc<Style>,
}

/// A page in the window, and where the mouse can do something.
pub(crate) struct Laid {
    page: Rc<Page>,
    scrolls: Vec<f32>,
    /// Text that can be selected.
    texts: Vec<Hitbox>,
    links: Vec<(usize, Hitbox)>,
    /// The figures that open when they are pressed.
    pictures: Vec<(usize, Hitbox)>,
    /// The blocks with a button.
    blocks: Vec<Hitbox>,
    tables: Vec<Hitbox>,
    /// The buttons and tooltips.
    floating: Vec<AnyElement>,
}

impl Element for Sheet {
    type RequestLayoutState = ();
    type PrepaintState = Laid;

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
        _: &mut App,
    ) -> (LayoutId, ()) {
        let (document, style) = (self.document.clone(), self.style.clone());
        let mut layout = LayoutStyle::default();
        layout.size.width = relative(1.).into();
        let id = window.request_measured_layout(layout, move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                AvailableSpace::MinContent => px(0.),
                AvailableSpace::MaxContent => px(1e6),
            });
            let page = document.borrow_mut().page(&style, f32::from(width), window);
            size(width, px(page.height))
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Laid {
        let width = f32::from(bounds.size.width);
        let page = self.document.borrow_mut().page(&self.style, width, window);
        let visible = bounds.intersect(&window.content_mask().bounds);
        let scrolls = self.markdown.update(cx, |markdown, cx| {
            let scrolls = markdown.scrolls(&page);
            let seen = Seen {
                bounds,
                visible,
                page: page.clone(),
                scrolls: scrolls.clone(),
            };
            markdown.show(seen, cx);
            markdown.draw_diagrams(&page, cx);
            scrolls
        });
        let mut laid = Laid {
            scrolls,
            texts: Vec::new(),
            links: Vec::new(),
            pictures: Vec::new(),
            blocks: Vec::new(),
            tables: Vec::new(),
            floating: Vec::new(),
            page,
        };
        self.show_reached(&mut laid, bounds.origin, window, cx);
        self.place(&mut laid, bounds.origin, window);
        self.float(&mut laid, bounds.origin, window, cx);
        laid
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        laid: &mut Laid,
        window: &mut Window,
        cx: &mut App,
    ) {
        let markdown = self.markdown.read(cx);
        let document = self.document.borrow();
        let Some(blocks) = document.blocks() else {
            return;
        };
        let elapsed = markdown.elapsed();
        let painter = Painter {
            origin: bounds.origin,
            page: &laid.page,
            style: &self.style,
            scrolls: &laid.scrolls,
            selected: markdown.selected(cx),
            marking: self.style.selected,
            found: markdown.found(cx),
            hovered: markdown.hovered_link(),
            figures: &blocks.figures,
            pictures: document.pictures(),
            elapsed,
        };
        painter.paint(window, cx);
        let seen = window.content_mask().bounds;
        let pictures = laid.page.pictures.iter().map(|picture| picture.item);
        let in_sight =
            pictures.filter(|picture| (picture.area.bounds() + bounds.origin).intersects(&seen));
        let rest = document.rest(in_sight.map(|picture| picture.figure), elapsed);
        drop(document);
        self.markdown
            .update(cx, |markdown, cx| markdown.rest(rest, cx));
        for text in &laid.texts {
            window.set_cursor_style(CursorStyle::IBeam, text);
        }
        for (_, link) in &laid.links {
            window.set_cursor_style(CursorStyle::PointingHand, link);
        }
        // The original shows a magnifying glass, which GPUI doesn't have.
        for (_, picture) in &laid.pictures {
            window.set_cursor_style(CursorStyle::PointingHand, picture);
        }
        self.listen(laid, window);
        self.paint_ring(laid, bounds.origin, window, cx);
        for element in &mut laid.floating {
            element.paint(window, cx);
        }
    }
}

impl Sheet {
    /// Finds where the mouse can do something, as far as it can be seen.
    fn place(&self, laid: &mut Laid, origin: Point<Pixels>, window: &mut Window) {
        let normal = HitboxBehavior::Normal;
        let page = laid.page.clone();
        for button in &page.buttons {
            laid.blocks
                .push(window.insert_hitbox(button.block.bounds() + origin, normal));
        }
        for table in &page.scrolled {
            laid.tables
                .push(window.insert_hitbox(table.area.bounds() + origin, normal));
        }
        let document = self.document.borrow();
        let Some(blocks) = document.blocks() else {
            return;
        };
        // Where a part of the page is, and how much of it can be seen.
        let scrolls = laid.scrolls.clone();
        let within = |scrolled: Option<usize>| {
            let table = scrolled.map(|at| page.scrolled[at].area.bounds() + origin);
            let scroll = Page::scroll(&scrolls, scrolled);
            let mask = table.map(|bounds| ContentMask { bounds });
            (mask, origin - point(px(scroll), px(0.)))
        };
        for text in page.texts.iter().filter(|text| !text.item.is_marker) {
            let (mask, origin) = within(text.scrolled);
            window.with_content_mask(mask, |window| {
                let seen = window.content_mask().bounds;
                let text = &text.item;
                for line in &text.lines {
                    let area = text.area(line, line.range.start, line.text_end).bounds() + origin;
                    if area.bottom() < seen.top() {
                        continue;
                    }
                    if area.top() > seen.bottom() {
                        break;
                    }
                    laid.texts.push(window.insert_hitbox(area, normal));
                    for (part, look) in text.passage.looks_in(line.range.start..line.text_end) {
                        if let Some(link) = look.link.filter(|link| !blocks.links[*link].is_inert())
                        {
                            let area = text.area(line, part.start, part.end).bounds() + origin;
                            laid.links.push((link, window.insert_hitbox(area, normal)));
                        }
                    }
                }
            });
        }
        for picture in &page.pictures {
            let (mask, origin) = within(picture.scrolled);
            let PlacedPicture { figure, area, .. } = picture.item;
            let hitbox = window.with_content_mask(mask, |window| {
                window.insert_hitbox(area.bounds() + origin, normal)
            });
            match blocks.figures[figure].link {
                Some(link) if blocks.links[link].is_inert() => {}
                Some(link) => laid.links.push((link, hitbox)),
                None => laid.pictures.push((figure, hitbox)),
            }
        }
    }

    /// Scrolls to what the keyboard went to.
    fn show_reached(
        &self,
        laid: &mut Laid,
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let reached = self
            .markdown
            .update(cx, |markdown, _| markdown.take_reached());
        let page = laid.page.clone();
        let is_reached = |stop: &&Stop| reached.map(Goal::Press) == Some(stop.goal);
        let Some(stop) = page.stops.iter().find(is_reached) else {
            return;
        };
        let mut left = 0.;
        if let Some(at) = stop.scrolled {
            left = scroll_to(stop, laid.scrolls[at], page.scrolled[at].area);
            laid.scrolls[at] = left;
            self.markdown
                .update(cx, |markdown, _| markdown.scroll_to(at, left));
        }
        let bounds = bounds_of(stop, origin - point(px(left), px(0.)));
        window.request_autoscroll(bounds);
        let markdown = self.markdown.clone();
        window.defer(cx, move |_, cx| {
            markdown.update(cx, |_, cx| cx.emit(Reached(bounds)));
        });
    }

    fn paint_ring(&self, laid: &Laid, origin: Point<Pixels>, window: &mut Window, cx: &App) {
        let markdown = self.markdown.read(cx);
        let page = &laid.page;
        let has_ring = |stop: &&Stop| matches!(stop.goal, Goal::Press(on) if markdown.has_ring(on));
        let Some(stop) = page.stops.iter().find(has_ring) else {
            return;
        };
        let is_inline = |figure| {
            let mut pictures = page.pictures.iter().map(|picture| picture.item);
            pictures.any(|picture| picture.figure == figure && picture.is_inline)
        };
        let radius = match stop.goal {
            Goal::Press(Pressable::Picture(at)) if !is_inline(at) => PICTURE_RADIUS,
            _ => 0.,
        };
        let mask = stop.scrolled.map(|at| ContentMask {
            bounds: page.scrolled[at].area.bounds() + origin,
        });
        let scroll = px(Page::scroll(&laid.scrolls, stop.scrolled));
        let origin = origin - point(scroll, px(0.));
        window.with_content_mask(mask, |window| {
            paint_ring(
                &stop.parts,
                radius,
                cx.theme().colors.ring.into(),
                origin,
                window,
            );
        });
    }

    /// Adds what is in front of the page: the buttons that copy, diagrams, and what links say about themselves.
    fn float(&self, laid: &mut Laid, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let markdown = self.markdown.clone();
        let page = laid.page.clone();
        // The keyboard goes through them in this order.
        for stop in &page.stops {
            let (corner, mut element) = match stop.goal {
                Goal::Copy(at) => {
                    let button = &page.buttons[at];
                    let (inset, element) =
                        Markdown::copy_button(&markdown, at, &button.copies, &self.style, cx);
                    let corner = point(
                        px(button.block.right()) - inset.x,
                        px(button.block.y) + inset.y,
                    );
                    (corner, element.into_any_element())
                }
                Goal::Press(on) => {
                    let first = stop.parts.first().copied().unwrap_or_default();
                    let scroll = px(Page::scroll(&laid.scrolls, stop.scrolled));
                    let element = Markdown::stop(&markdown, on, stop, window, cx);
                    let corner = first.bounds().origin - point(scroll, px(0.));
                    (corner, element.into_any_element())
                }
            };
            element.prepaint_as_root(origin + corner, size_of_content(), window, cx);
            laid.floating.push(element);
        }
        for placed in &page.diagrams {
            let placed = placed.item;
            let Some((mut element, is_whole)) = Markdown::diagram(&markdown, &placed, cx) else {
                continue;
            };
            let area = placed.area.bounds() + origin;
            if is_whole {
                let room = area.size.map(AvailableSpace::Definite);
                element.prepaint_as_root(area.origin, room, window, cx);
            } else {
                let own = element.layout_as_root(size_of_content(), window, cx);
                let inset = px(DIAGRAM_BUTTON);
                let corner = point(area.right() - own.width - inset, area.top() + inset);
                element.prepaint_at(corner, window, cx);
            }
            laid.floating.push(element);
        }
        for (link, tooltip) in Markdown::tooltips(&markdown, window, cx) {
            let parts = laid
                .links
                .iter()
                .filter(|(of, _)| *of == link)
                .map(|(_, hitbox)| hitbox.bounds);
            let Some(bounds) = parts.reduce(|all, part| all.union(&part)) else {
                continue;
            };
            let anchor = div()
                .relative()
                .w(bounds.size.width)
                .h(bounds.size.height)
                .child(tooltip);
            let mut anchor = anchor.into_any_element();
            anchor.prepaint_as_root(bounds.origin, size_of_content(), window, cx);
            laid.floating.push(anchor);
        }
    }

    fn listen(&self, laid: &Laid, window: &mut Window) {
        let (links, blocks) = (Rc::new(laid.links.clone()), laid.blocks.clone());
        let pictures = Rc::new(laid.pictures.clone());
        let link_at = {
            let links = links.clone();
            move |window: &Window| {
                links
                    .iter()
                    .find(|(_, hitbox)| hitbox.is_hovered(window))
                    .map(|(link, _)| *link)
            }
        };

        let (markdown, at) = (self.markdown.clone(), link_at.clone());
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
            if phase.bubble() {
                let is_hovered = |hitbox: &Hitbox| hitbox.is_hovered(window);
                let blocks = blocks.iter().map(is_hovered).collect();
                let hover = Hover {
                    link: at(window),
                    blocks,
                };
                Markdown::hover(&markdown, hover, cx);
            }
        });
        let markdown = self.markdown.clone();
        window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
            if phase.bubble() {
                Markdown::hover(&markdown, Hover::default(), cx);
            }
        });

        let pressable_at = move |window: &Window| {
            let picture = || {
                let hovered = pictures
                    .iter()
                    .find(|(_, hitbox)| hitbox.is_hovered(window));
                hovered.map(|(figure, _)| Pressable::Picture(*figure))
            };
            link_at(window).map(Pressable::Link).or_else(picture)
        };

        for (link, hitbox) in links.iter() {
            let (link, markdown) = (*link, self.markdown.clone());
            on_long_press(hitbox.clone(), window, move |at, _, cx| {
                markdown.update(cx, |markdown, cx| {
                    markdown.follow(link, Press::Menu(at), cx)
                });
                true
            });
        }
        let (markdown, at) = (self.markdown.clone(), pressable_at.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            let Some(pressed) = at(window).filter(|_| phase.bubble()) else {
                return;
            };
            match (pressed, event.button) {
                (Pressable::Link(link), MouseButton::Right) => {
                    markdown.update(cx, |markdown, cx| {
                        markdown.follow(link, Press::Menu(event.position), cx);
                    });
                }
                (Pressable::Link(_), button)
                | (Pressable::Picture(_), button @ MouseButton::Left) => {
                    markdown.update(cx, |markdown, cx| {
                        markdown.press(pressed, button);
                        markdown.focus(pressed, window, cx);
                    });
                }
                (Pressable::Picture(_), _) => return,
            }
            cx.stop_propagation();
            window.prevent_default();
        });
        let markdown = self.markdown.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase.bubble() {
                let on = pressable_at(window);
                markdown.update(cx, |markdown, cx| markdown.release(on, event, cx));
            }
        });

        let (markdown, tables) = (self.markdown.clone(), laid.tables.clone());
        if tables.is_empty() {
            return;
        }
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            let Some(table) = tables
                .iter()
                .position(|table| table.should_handle_scroll(window))
            else {
                return;
            };
            let delta = event.delta.pixel_delta(window.line_height());
            if phase.bubble() && delta.x.abs() > delta.y.abs() {
                cx.stop_propagation();
                markdown.update(cx, |markdown, cx| {
                    markdown.scroll(table, -f32::from(delta.x), cx)
                });
            }
        });
    }
}

fn size_of_content() -> gpui::Size<AvailableSpace> {
    size(AvailableSpace::MaxContent, AvailableSpace::MaxContent)
}
