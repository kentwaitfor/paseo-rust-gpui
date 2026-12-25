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
use paseo_content::markdown::{Kind, Node};

use super::blocks::{self, Blocks};
use super::face::Fonts;
use super::markdown::{Hover, Markdown, Press};
use super::page::{Area, Page, SetText, lay};
use super::paint::Painter;
use super::passage::Line;
use super::selection::Seen;
use super::style::Style;

/// A document, and what is known of how to show it.
pub(crate) struct Document {
    node: Node,
    blocks: Option<(Style, f32, Rc<Blocks>)>,
    page: Option<(f32, Rc<Page>)>,
}

impl Document {
    pub fn new(node: Node) -> Self {
        Self {
            node,
            blocks: None,
            page: None,
        }
    }

    pub fn node(&self) -> &Node {
        &self.node
    }

    /// What the page consists of that was made last.
    pub fn blocks(&self) -> Option<&Rc<Blocks>> {
        self.blocks.as_ref().map(|(_, _, blocks)| blocks)
    }

    /// One of the quotes, in the order in which they start.
    pub fn quote(&self, number: usize) -> Option<&Node> {
        fn find<'n>(node: &'n Node, left: &mut usize) -> Option<&'n Node> {
            if node.kind == Kind::Quote {
                if *left == 0 {
                    return Some(node);
                }
                *left -= 1;
            }
            node.children.iter().find_map(|child| find(child, left))
        }
        find(&self.node, &mut { number })
    }

    pub fn page(&mut self, style: &Style, width: f32, window: &Window) -> Rc<Page> {
        let scale = window.scale_factor();
        let fonts = Fonts {
            system: window.text_system(),
            ui: &style.choices.ui,
            mono: &style.choices.mono,
            scale,
        };
        let is_current = |(of, at, _): &(Style, f32, Rc<Blocks>)| of == style && *at == scale;
        if !self.blocks.as_ref().is_some_and(is_current) {
            let blocks = Rc::new(blocks::read(&self.node, style, &fonts));
            self.blocks = Some((style.clone(), scale, blocks));
            self.page = None;
        }
        let (_, _, blocks) = self.blocks.as_ref().expect("they were read above");
        match &self.page {
            Some((of, page)) if *of == width => page.clone(),
            _ => {
                let page = Rc::new(lay(blocks, width, &fonts));
                self.page = Some((width, page.clone()));
                page
            }
        }
    }
}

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
        let scrolls = self.markdown.update(cx, |markdown, cx| {
            let scrolls = markdown.scrolls(&page);
            let seen = Seen {
                bounds,
                page: page.clone(),
                scrolls: scrolls.clone(),
            };
            markdown.show(seen, cx);
            scrolls
        });
        let mut laid = Laid {
            scrolls,
            texts: Vec::new(),
            links: Vec::new(),
            blocks: Vec::new(),
            tables: Vec::new(),
            floating: Vec::new(),
            page,
        };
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
        let painter = Painter {
            origin: bounds.origin,
            page: &laid.page,
            style: &self.style,
            scrolls: &laid.scrolls,
            selected: markdown.selected(cx),
            hovered: markdown.hovered_link(),
        };
        painter.paint(window, cx);
        for text in &laid.texts {
            window.set_cursor_style(CursorStyle::IBeam, text);
        }
        for (_, link) in &laid.links {
            window.set_cursor_style(CursorStyle::PointingHand, link);
        }
        self.listen(laid, window);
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
        for text in page.texts.iter().filter(|text| !text.item.is_marker) {
            let table = text
                .scrolled
                .map(|at| page.scrolled[at].area.bounds() + origin);
            let mask = table.map(|bounds| ContentMask { bounds });
            let origin = origin - point(px(Page::scroll(&laid.scrolls, text.scrolled)), px(0.));
            window.with_content_mask(mask, |window| {
                let seen = window.content_mask().bounds;
                let text = &text.item;
                for line in &text.lines {
                    let area =
                        text_area(text, line, line.range.start, line.text_end).bounds() + origin;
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
                            let area =
                                text_area(text, line, part.start, part.end).bounds() + origin;
                            laid.links.push((link, window.insert_hitbox(area, normal)));
                        }
                    }
                }
            });
        }
    }

    /// Adds what is in front of the page: the buttons that copy, and what links say about themselves.
    fn float(&self, laid: &mut Laid, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let markdown = self.markdown.clone();
        let page = laid.page.clone();
        for (at, button) in page.buttons.iter().enumerate() {
            let (inset, element) =
                Markdown::copy_button(&markdown, at, &button.copies, &self.style, cx);
            let corner = point(
                px(button.block.right()) - inset.x,
                px(button.block.y) + inset.y,
            );
            let mut element = element.into_any_element();
            element.prepaint_as_root(origin + corner, size_of_content(), window, cx);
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

        let (markdown, at) = (self.markdown.clone(), link_at.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if let (true, Some(link)) = (phase.bubble(), at(window)) {
                cx.stop_propagation();
                window.prevent_default();
                markdown.update(cx, |markdown, cx| match event.button {
                    MouseButton::Right => markdown.follow(link, Press::Menu(event.position), cx),
                    button => markdown.press(link, button),
                });
            }
        });
        let markdown = self.markdown.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase.bubble() {
                let link = link_at(window);
                markdown.update(cx, |markdown, cx| markdown.release(link, event, cx));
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

/// Where a part of a line is, as high as its letters are.
fn text_area(text: &SetText, line: &Line, start: usize, end: usize) -> Area {
    let left = text.x + line.x - text.passage.x(line.range.start);
    let reaches = text
        .passage
        .stretches_in(start..end)
        .map(|stretch| stretch.reach);
    let reach = reaches.reduce(|all, reach| all.max(reach));
    let (above, below) = reach.map_or((0., 0.), |reach| (reach.above, reach.below));
    Area {
        x: left + text.passage.x(start),
        y: text.y + line.baseline - above,
        width: text.passage.x(end) - text.passage.x(start),
        height: above + below,
    }
}
