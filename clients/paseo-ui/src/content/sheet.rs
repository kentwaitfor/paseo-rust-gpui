//! The element that shows a document, and what a mouse can do with it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, CursorStyle, Element, ElementId, Entity,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, LayoutId, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent,
    Style as LayoutStyle, Window, div, point, px, relative, size,
};
use paseo_content::markdown::prepare::{Image, ImageState, Prepared};
use paseo_content::markdown::{Breaks, Kind, Node, parse};

use super::blocks::{self, Blocks};
use super::face::Fonts;
use super::markdown::{Hover, Markdown, Press, Pressable};
use super::page::{Area, Page, PlacedPicture, SetText, lay};
use super::paint::Painter;
use super::passage::Line;
use super::picture::{Bitmap, Picture, Pictures};
use super::selection::Seen;
use super::style::Style;

/// A document, and what is known of how to show it.
pub(crate) struct Document {
    prepared: Prepared,
    pictures: Pictures,
    node: Node,
    blocks: Option<(Style, f32, Rc<Blocks>)>,
    page: Option<(f32, Rc<Page>)>,
}

impl Document {
    pub fn new(prepared: Prepared) -> Self {
        let pictures = Pictures::new();
        Self {
            node: read(&prepared, &pictures),
            prepared,
            pictures,
            blocks: None,
            page: None,
        }
    }

    pub fn images(&self) -> &[Image] {
        &self.prepared.images
    }

    /// Whether nothing is known yet about a picture.
    pub fn is_waiting_for(&self, source: &str) -> bool {
        matches!(self.pictures.get(source), None | Some(Picture::Pending))
    }

    pub fn set_picture(&mut self, source: String, picture: Picture) {
        self.pictures.insert(source, picture);
        self.node = read(&self.prepared, &self.pictures);
        self.blocks = None;
        self.page = None;
    }

    /// The picture of a figure, if it is there.
    pub fn bitmap(&self, figure: usize) -> Option<&Arc<Bitmap>> {
        let figure = self.blocks()?.figures.get(figure)?;
        match self.pictures.get(&figure.source)? {
            Picture::Ready(bitmap) => Some(bitmap),
            Picture::Pending | Picture::Unavailable => None,
        }
    }

    /// For how long the pictures in sight stay as they are, if one of them moves.
    fn rest(&self, figures: impl Iterator<Item = usize>, elapsed: Duration) -> Option<Duration> {
        let moving = figures.filter_map(|figure| self.bitmap(figure)?.frame(elapsed));
        moving.map(|(_, rest)| rest).min()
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
            let blocks = Rc::new(blocks::read(&self.node, style, &fonts, &self.pictures));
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

/// What stands for a picture that is there while its text is read. Its own address may be one that can't be written.
const READY: &str = "paseo-picture:";

fn read(prepared: &Prepared, pictures: &Pictures) -> Node {
    let names: HashMap<&str, String> = prepared
        .images
        .iter()
        .enumerate()
        .map(|(at, image)| (image.source.as_str(), format!("{READY}{at}")))
        .collect();
    let shown = prepared.render(|source| match pictures.get(source) {
        None | Some(Picture::Pending) => ImageState::Pending,
        Some(Picture::Ready(_)) => ImageState::Ready(names.get(source).map(String::as_str)),
        Some(Picture::Unavailable) => ImageState::Unavailable,
    });
    let mut node = parse(&shown, Breaks::Hard);
    name(&mut node, &prepared.images);
    prepared.links.apply(&mut node);
    node
}

/// Gives pictures their own addresses back.
fn name(node: &mut Node, images: &[Image]) {
    if let Kind::Image(target) = &mut node.kind {
        let number = target.url.strip_prefix(READY);
        let image = number.and_then(|number| images.get(number.parse::<usize>().ok()?));
        if let Some(image) = image {
            target.url.clone_from(&image.source);
        }
    }
    for child in &mut node.children {
        name(child, images);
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
            pictures: Vec::new(),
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
            hovered: markdown.hovered_link(),
            figures: &blocks.figures,
            pictures: &document.pictures,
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
                    markdown.update(cx, |markdown, _| markdown.press(pressed, button));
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
