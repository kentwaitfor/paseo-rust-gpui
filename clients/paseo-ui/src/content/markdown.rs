//! The view of a Markdown text.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Entity, EventEmitter, Modifiers, MouseButton,
    MouseUpEvent, Pixels, Point, Subscription, Task, Window, div, point, px,
};
use paseo_content::diagrams::Request;
use paseo_content::links::{Origin, Tooltip as Said};
use paseo_content::markdown::copy::{self, Spot};
use paseo_content::markdown::prepare::{Growth, Options};
use paseo_content::markdown::reveal::Reveal;

use super::blocks::Copies;
use super::diagram::{Diagram, page_width, still};
use super::document::Document;
use super::page::{Page, PlacedDiagram};
use super::picture::{self, Bitmap, Picture};
use super::selection::{Place, Seen, Selection};
use super::sheet::Sheet;
use super::stops::Focused;
use super::style::{CODE_RADIUS, Choices, Density, GLYPH_INSET, Style};
use crate::button::{self, icon_button};
use crate::control::{Control, Stage, Tooltip, faded, tooltip};
use crate::device::PhoneApp;
use crate::diagrams;
use crate::floating::{Side, beside};
use crate::font::lines;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{MERMAID_DIAGRAM, MERMAID_LARGER, MERMAID_SOURCE, Name, Named};
use crate::pointer::Pointer;
use crate::theme::ActiveTheme;
use crate::zoom::{Act, Action};

const LINK_DELAY: Duration = Duration::from_millis(400);
/// How long a button tells that it has copied something.
const COPIED: Duration = Duration::from_millis(1500);

/// Tells where a link leads, if the text of the link alone does not. For files in a workspace.
pub type KnownPlace = Rc<dyn Fn(&Followed, &App) -> Option<String>>;

/// A link that somebody pressed.
#[derive(Debug, Clone, PartialEq)]
pub struct Followed {
    pub url: String,
    /// Whether nobody wrote it as a link.
    pub is_found: bool,
    pub is_code: bool,
}

impl Followed {
    pub fn origin(&self) -> Origin {
        match (self.is_found, self.is_code) {
            (false, _) => Origin::Written,
            (true, false) => Origin::Text,
            (true, true) => Origin::Code,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Press {
    Click {
        button: MouseButton,
        modifiers: Modifiers,
    },
    /// The right button or a finger that rests there, for a menu at this place in the window.
    Menu(Point<Pixels>),
}

/// A link that the mouse is over now, or that the keyboard reached. Its tooltip comes soon.
#[derive(Debug, Clone, PartialEq)]
pub struct Hovered(pub Followed);

/// A picture that somebody pressed to see it larger.
#[derive(Debug, Clone)]
pub struct Enlarged(pub Arc<Bitmap>);

/// The text has another height now, although it says the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reshaped;

/// The keyboard went to something in a text, which is here in the window. A list of GPUI scrolls there by itself, and
/// whoever shows the text in another way has to do it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reached(pub Bounds<Pixels>);

/// What can be pressed in a text, by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Pressable {
    Link(usize),
    Picture(usize),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Hover {
    pub link: Option<usize>,
    /// For each block with a button, whether the mouse is on it.
    pub blocks: Vec<bool>,
}

/// How a growing text is shown bit by bit.
struct Pace {
    reveal: Reveal,
    clock: Box<dyn Fn(&App) -> Duration>,
    /// Whether the next frame will show more.
    is_waiting: bool,
}

impl Pace {
    fn new(shown: &str, cx: &App) -> Self {
        let start = cx.background_executor().now();
        Self {
            reveal: Reveal::new(shown),
            clock: Box::new(move |cx| cx.background_executor().now() - start),
            is_waiting: false,
        }
    }
}

pub struct Markdown {
    document: Rc<RefCell<Document>>,
    pace: Option<Pace>,
    choices: Choices,
    density: Density,
    /// Where it is among other texts that can be selected with it.
    place: Place,
    selection: Option<(Entity<Selection>, Subscription)>,
    known: Option<KnownPlace>,
    hover: Hover,
    pressed: Option<(Pressable, MouseButton)>,
    pub(crate) focused: Focused,
    tooltips: BTreeMap<usize, Entity<Stage>>,
    scrolls: Vec<f32>,
    /// The buttons that have just copied something.
    copied: BTreeMap<usize, Task<()>>,
    /// How long its moving pictures have been seen, and the wait for their next change.
    elapsed: Duration,
    motion: Option<Task<()>>,
    diagrams: Vec<Diagram>,
    draws_diagrams: bool,
}

impl EventEmitter<(Followed, Press)> for Markdown {}
impl EventEmitter<Enlarged> for Markdown {}
impl EventEmitter<Hovered> for Markdown {}
impl EventEmitter<Reshaped> for Markdown {}
impl EventEmitter<Reached> for Markdown {}

impl Markdown {
    pub fn new(source: &str, options: Options, choices: Choices, density: Density) -> Self {
        Self {
            document: Rc::new(RefCell::new(Document::new(source, options))),
            pace: None,
            choices,
            density,
            place: Place::default(),
            selection: None,
            known: None,
            hover: Hover::default(),
            pressed: None,
            focused: Focused::default(),
            tooltips: BTreeMap::new(),
            scrolls: Vec::new(),
            copied: BTreeMap::new(),
            elapsed: Duration::ZERO,
            motion: None,
            diagrams: Vec::new(),
            draws_diagrams: true,
        }
    }

    /// Diagrams stay code.
    #[must_use]
    pub(crate) fn without_diagrams(mut self) -> Self {
        self.draws_diagrams = false;
        self
    }

    /// Shows another text, most often the same one with more in it. What still fits stays: pictures, how far tables are
    /// scrolled, what is selected and what buttons say.
    pub fn set_source(
        &mut self,
        source: &str,
        growth: Growth,
        options: Options,
        cx: &mut Context<Self>,
    ) {
        self.pace = None;
        self.show_text(source, growth, Some(options), cx);
    }

    /// As [`set_source`], but new text comes at an even pace while it grows, as Paseo shows what an agent writes.
    ///
    /// [`set_source`]: Self::set_source
    pub fn grow(
        &mut self,
        source: &str,
        growth: Growth,
        options: Options,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut pace = self
            .pace
            .take()
            .unwrap_or_else(|| Pace::new(self.document.borrow().source(), cx));
        pace.reveal.set_text(source, growth);
        self.show_text(pace.reveal.shown(), growth, Some(options), cx);
        self.go_on(pace, window, cx);
    }

    /// Shows a little more of a growing text with each frame.
    fn go_on(&mut self, mut pace: Pace, window: &mut Window, cx: &mut Context<Self>) {
        if !pace.reveal.is_settled() && !pace.is_waiting {
            pace.is_waiting = true;
            cx.on_next_frame(window, |markdown, window, cx| {
                let Some(mut pace) = markdown.pace.take() else {
                    return;
                };
                pace.is_waiting = false;
                if !pace.reveal.is_settled() {
                    pace.reveal.advance((pace.clock)(cx));
                    markdown.show_text(pace.reveal.shown(), Growth::Growing, None, cx);
                }
                markdown.go_on(pace, window, cx);
            });
        }
        self.pace = Some(pace);
    }

    fn show_text(
        &mut self,
        source: &str,
        growth: Growth,
        options: Option<Options>,
        cx: &mut Context<Self>,
    ) {
        if self.document.borrow().is_of(source, growth, options) {
            return;
        }
        let edges = self.selection.as_ref().map_or_else(Vec::new, |selection| {
            selection.0.read(cx).leaves_at_edges(self.place)
        });
        let kind = |document: &Document, leaf| Some(document.node().leaf(leaf)?.kind.clone());
        let mut document = self.document.borrow_mut();
        let before: Vec<_> = edges.iter().map(|leaf| kind(&document, *leaf)).collect();
        document.set_source(source, growth, options);
        let changed = edges
            .into_iter()
            .zip(before)
            .filter(|(leaf, before)| kind(&document, *leaf) != *before)
            .map(|(leaf, _)| leaf)
            .collect::<Vec<_>>();
        drop(document);
        if let Some((selection, _)) = self.selection.as_ref().filter(|_| !changed.is_empty()) {
            selection.update(cx, |selection, cx| {
                selection.leave(self.place, &changed, cx)
            });
        }
        cx.notify();
    }

    /// How much of a growing text is shown, in bytes. What is around it can tell by this when it needs more room.
    pub fn shown_length(&self) -> usize {
        self.document.borrow().source().len()
    }

    /// For another size of the window, or other settings.
    pub fn set_look(&mut self, choices: Choices, density: Density, cx: &mut Context<Self>) {
        if self.choices != choices || self.density != density {
            self.choices = choices;
            self.density = density;
            cx.notify();
        }
    }

    /// The pictures that it waits for, by where they are. [`picture_place`] tells how to get them.
    ///
    /// [`picture_place`]: paseo_content::links::picture_place
    pub fn missing_pictures(&self) -> Vec<String> {
        let document = self.document.borrow();
        let mut missing: Vec<String> = Vec::new();
        for image in document.images() {
            if document.is_waiting_for(&image.source) && !missing.contains(&image.source) {
                missing.push(image.source.clone());
            }
        }
        missing
    }

    pub fn set_picture(&mut self, source: &str, picture: Picture, cx: &mut Context<Self>) {
        let is_text = matches!(picture, Picture::Unavailable);
        self.document
            .borrow_mut()
            .set_picture(source.to_owned(), picture);
        // The figures have other numbers then, and so has what follows them.
        self.pressed = None;
        if let Some((selection, _)) = &self.selection
            && is_text
            && self.selected(cx).is_some()
        {
            selection.update(cx, Selection::clear);
        }
        cx.notify();
    }

    /// How long its moving pictures have been seen.
    pub(crate) fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// Draws it again when a moving picture changes, if one is in sight.
    pub(crate) fn rest(&mut self, rest: Option<Duration>, cx: &mut Context<Self>) {
        let Some(rest) = rest else {
            self.motion = None;
            return;
        };
        if self.motion.is_some() {
            return;
        }
        let wait = cx.background_executor().timer(rest);
        self.motion = Some(cx.spawn(async move |markdown, cx| {
            wait.await;
            // The text may be gone by then.
            let _ = markdown.update(cx, |markdown, cx| {
                markdown.elapsed += rest;
                markdown.motion = None;
                cx.notify();
            });
        }));
    }

    /// Lets people select in it, together with the other texts of the selection.
    #[must_use]
    pub fn selected_in(
        mut self,
        selection: &Entity<Selection>,
        place: Place,
        cx: &mut Context<Self>,
    ) -> Self {
        // It can be copied before anybody has seen it.
        selection.update(cx, |selection, _| {
            selection.add(place, (&self.document).into())
        });
        let changes = cx.observe(selection, |_, _, cx| cx.notify());
        self.selection = Some((selection.clone(), changes));
        self.place = place;
        self
    }

    #[must_use]
    pub fn known_places(mut self, known: KnownPlace) -> Self {
        self.known = Some(known);
        self
    }

    /// How far each table is scrolled that is too wide for the page.
    pub(crate) fn scrolls(&mut self, page: &Page) -> Vec<f32> {
        self.scrolls.resize(page.scrolled.len(), 0.);
        for (scroll, table) in self.scrolls.iter_mut().zip(&page.scrolled) {
            *scroll = scroll.clamp(0., (table.width - table.area.width).max(0.));
        }
        self.scrolls.clone()
    }

    pub(crate) fn scroll_to(&mut self, table: usize, to: f32) {
        if let Some(scroll) = self.scrolls.get_mut(table) {
            *scroll = to;
        }
    }

    pub(crate) fn scroll(&mut self, table: usize, by: f32, cx: &mut Context<Self>) {
        if let Some(scroll) = self.scrolls.get_mut(table) {
            // Drawing keeps it within its limits.
            *scroll += by;
            cx.notify();
        }
    }

    pub(crate) fn show(&self, seen: Seen, cx: &mut Context<Self>) {
        if let Some((selection, _)) = &self.selection {
            selection.update(cx, |selection, _| {
                selection.show(self.place, (&self.document).into(), seen)
            });
        }
    }

    pub(crate) fn selected(&self, cx: &App) -> Option<Range<Spot>> {
        self.selection.as_ref()?.0.read(cx).within(self.place)
    }

    pub(crate) fn found(&self, cx: &App) -> Option<Range<Spot>> {
        self.selection.as_ref()?.0.read(cx).found_in(self.place)
    }

    pub(crate) fn hovered_link(&self) -> Option<usize> {
        self.hover.link
    }

    pub(crate) fn hover(markdown: &Entity<Self>, hover: Hover, cx: &mut App) {
        // A moving mouse tells all texts, and most have nothing new.
        let last = &markdown.read(cx).hover;
        let is_same = *last == hover
            || last.link == hover.link
                && !last.blocks.contains(&true)
                && !hover.blocks.contains(&true);
        if is_same {
            return;
        }
        markdown.update(cx, |markdown, cx| {
            let last = std::mem::replace(&mut markdown.hover, hover);
            let link = markdown.hover.link;
            if last.link != link {
                // The keyboard may still be there.
                let left = last
                    .link
                    .filter(|link| !markdown.has_ring(Pressable::Link(*link)));
                if let Some(link) = left {
                    markdown.hide_tooltip(link, cx);
                }
                if let Some(link) = link.filter(|_| !Pointer::of(cx).is_finger()) {
                    markdown.show_tooltip(link, LINK_DELAY, cx);
                }
            }
            cx.notify();
        });
    }

    pub(crate) fn show_tooltip(&mut self, link: usize, delay: Duration, cx: &mut Context<Self>) {
        self.tooltips
            .retain(|_, stage| stage.read(cx).shown().is_some());
        let tooltip = self.tooltips.entry(link).or_insert_with(|| {
            let stage = cx.new(|_| Stage::Hidden);
            cx.observe(&stage, |_, _, cx| cx.notify()).detach();
            stage
        });
        if tooltip.read(cx).shown() != Some(false) {
            tooltip.update(cx, |stage, cx| stage.enter(delay, cx));
        }
        if let Some(followed) = self.followed(link) {
            cx.emit(Hovered(followed));
        }
    }

    pub(crate) fn hide_tooltip(&self, link: usize, cx: &mut Context<Self>) {
        if let Some(tooltip) = self.tooltips.get(&link) {
            tooltip.update(cx, Stage::leave);
        }
    }

    fn followed(&self, link: usize) -> Option<Followed> {
        let document = self.document.borrow();
        let link = document.blocks()?.links.get(link)?;
        Some(Followed {
            url: link.target.url.clone(),
            is_found: link.is_found,
            is_code: link.is_code,
        })
    }

    pub(crate) fn follow(&self, link: usize, press: Press, cx: &mut Context<Self>) {
        if let Some(followed) = self.followed(link) {
            cx.emit((followed, press));
        }
    }

    pub(crate) fn press(&mut self, on: Pressable, button: MouseButton) {
        self.pressed = Some((on, button));
    }

    pub(crate) fn release(
        &mut self,
        on: Option<Pressable>,
        event: &MouseUpEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(pressed) = self.pressed.take() else {
            return;
        };
        let link = match on.filter(|on| pressed == (*on, event.button)) {
            Some(Pressable::Link(link)) => link,
            Some(Pressable::Picture(figure)) => return self.enlarge(figure, cx),
            None => return,
        };
        self.hide_tooltip(link, cx);
        if let Some((selection, _)) = &self.selection {
            selection.update(cx, Selection::clear);
        }
        let press = Press::Click {
            button: event.button,
            modifiers: event.modifiers,
        };
        self.follow(link, press, cx);
    }

    pub(crate) fn enlarge(&self, figure: usize, cx: &mut Context<Self>) {
        if let Some(bitmap) = self.document.borrow().bitmap(figure) {
            cx.emit(Enlarged(bitmap.clone()));
        }
    }

    /// Copies a block of code or a quote.
    fn copy(&mut self, button: usize, copies: &Copies, cx: &mut Context<Self>) {
        let text = match copies {
            Copies::Code(code) => Some(code.to_string()),
            Copies::Quote(quote) => self
                .document
                .borrow()
                .quote(*quote)
                .and_then(copy::contents),
        };
        let Some(text) = text else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let wait = cx.background_executor().timer(COPIED);
        let reset = cx.spawn(async move |markdown, cx| {
            wait.await;
            // The text may be gone by then.
            let _ = markdown.update(cx, |markdown, cx| {
                markdown.copied.remove(&button);
                cx.notify();
            });
        });
        self.copied.insert(button, reset);
        cx.notify();
    }

    /// Takes the diagrams that are in the text now.
    fn look_for_diagrams(&mut self, cx: &mut Context<Self>) {
        if !self.draws_diagrams || !diagrams::can_be_drawn(cx) {
            return;
        }
        let document = self.document.borrow();
        let growth = document.growth();
        self.diagrams.truncate(document.diagrams().len());
        for (at, source) in document.diagrams().iter().enumerate() {
            match self.diagrams.get_mut(at) {
                Some(diagram) => diagram.change(source, growth, cx),
                None => self.diagrams.push(Diagram::new(source, growth, cx)),
            }
        }
        drop(document);
        self.frame_diagrams(cx);
    }

    /// Whether the text has another height now.
    fn frame_diagrams(&self, cx: &App) -> bool {
        let frames = self.diagrams.iter().map(|diagram| diagram.frame(cx));
        self.document.borrow_mut().set_frames(frames.collect())
    }

    /// Starts to draw what is still to be drawn, now that it is known how wide it can be.
    pub(crate) fn draw_diagrams(&mut self, page: &Page, cx: &mut Context<Self>) {
        for placed in &page.diagrams {
            let PlacedDiagram { number, area, .. } = placed.item;
            let Some(diagram) = self.diagrams.get_mut(number).filter(|_| area.width > 0.) else {
                continue;
            };
            diagram.width = area.width;
            if let Some(request) = diagram.next() {
                self.draw(number, request, cx);
            }
        }
    }

    fn draw(&mut self, number: usize, request: Request, cx: &mut Context<Self>) {
        let Some(diagram) = self.diagrams.get_mut(number) else {
            return;
        };
        let wanted = picture::Diagram {
            source: request.source.clone(),
            scheme: request.scheme,
        };
        let drawing = diagrams::draw(wanted, page_width(diagram.width, cx), cx);
        diagram.drawing = Some(cx.spawn(async move |markdown, cx| {
            let picture = drawing.await;
            // The text may be gone by then.
            let _ = markdown.update(cx, |markdown, cx| {
                markdown.finish_diagram(number, request, picture, cx);
            });
        }));
    }

    fn finish_diagram(
        &mut self,
        number: usize,
        request: Request,
        picture: Option<Arc<Bitmap>>,
        cx: &mut Context<Self>,
    ) {
        let Some(diagram) = self.diagrams.get_mut(number) else {
            return;
        };
        let (drawn, next) = diagram.finish(request, picture);
        if let Some(drawn) = drawn {
            diagrams::remember(drawn, cx);
        }
        if let Some(next) = next {
            self.draw(number, next, cx);
        }
        self.show_diagrams(cx);
    }

    fn show_diagrams(&mut self, cx: &mut Context<Self>) {
        if self.frame_diagrams(cx) {
            cx.emit(Reshaped);
        }
        cx.notify();
    }

    fn turn_diagram(&mut self, number: usize, shows_source: bool, cx: &mut Context<Self>) {
        if let Some(diagram) = self.diagrams.get_mut(number) {
            diagram.shows_source = shows_source;
            self.show_diagrams(cx);
        }
    }

    fn enlarge_diagram(&self, number: usize, cx: &mut Context<Self>) {
        let diagram = self.diagrams.get(number);
        if let Some(picture) = diagram.and_then(Diagram::picture) {
            cx.emit(Enlarged(picture.clone()));
        }
    }

    /// What lies on the place of a diagram, and whether it fills it: the picture, or a button in the corner of the source.
    pub(crate) fn diagram(
        markdown: &Entity<Self>,
        placed: &PlacedDiagram,
        cx: &mut App,
    ) -> Option<(AnyElement, bool)> {
        let number = placed.number;
        let does = |act: fn(&mut Self, usize, &mut Context<Self>)| -> Act {
            let markdown = markdown.downgrade();
            Rc::new(move |_, cx| {
                // The text may be gone by then.
                let _ = markdown.update(cx, |markdown, cx| act(markdown, number, cx));
            })
        };
        let enlarge = does(|markdown, number, cx| markdown.enlarge_diagram(number, cx));
        if placed.whole.is_none() {
            let diagram = markdown.read(cx).diagrams.get(number)?;
            diagram.picture()?;
            let turn = does(|markdown, number, cx| markdown.turn_diagram(number, false, cx));
            let name = markdown.read(cx).name(MERMAID_DIAGRAM.as_str(), number);
            return Some((diagram_button(name, turn, cx), false));
        }
        if PhoneApp::is_here(cx) {
            let picture = markdown.read(cx).diagrams.get(number)?.picture()?.clone();
            let picture = still(picture).on_click(move |_, window, cx| enlarge(window, cx));
            // Two in one text would hear each other's taps under the same id.
            let own = div().id(("diagram", number)).size_full().child(picture);
            return Some((own.into_any_element(), true));
        }
        let actions = || {
            let turn = does(|markdown, number, cx| markdown.turn_diagram(number, true, cx));
            let action = |name, label, icon, act| Action {
                name,
                label,
                icon,
                act,
            };
            vec![
                action(MERMAID_SOURCE, "View source", Icon::Code, turn),
                action(MERMAID_LARGER, "Fullscreen", Icon::Maximize2, enlarge),
            ]
        };
        let view = markdown.update(cx, |markdown, cx| {
            markdown.diagrams.get_mut(number)?.view(actions, cx)
        })?;
        let view = div()
            .size_full()
            .overflow_hidden()
            .rounded(px(CODE_RADIUS))
            // To move the picture is not to select text.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(view);
        Some((view.into_any_element(), true))
    }

    pub(crate) fn name(&self, kind: &str, number: usize) -> Name {
        let Place { message, part } = self.place;
        Name::of(kind, format_args!("{message}-{part}-{number}"))
    }

    /// The button that copies a block, and where it is from the block's right corner.
    pub(crate) fn copy_button(
        markdown: &Entity<Self>,
        number: usize,
        copies: &Copies,
        style: &Style,
        cx: &App,
    ) -> (Point<Pixels>, Control) {
        let this = markdown.read(cx);
        let is_narrow = style.density.is_narrow;
        let is_copied = this.copied.contains_key(&number);
        let label = match copies {
            _ if is_copied => "Copied",
            Copies::Code(_) => "Copy code",
            Copies::Quote(_) => "Copy quote",
        };
        let sizing = if is_narrow {
            Sizing::Touch
        } else {
            Sizing::Pointer
        };
        let place = button::Place::Block;
        let icon = if is_copied { Icon::Check } else { Icon::Copy };
        let theme = cx.theme();
        let name = this.name("block-copy", number);
        let is_code = matches!(copies, Copies::Code(_));
        let is_shown = is_narrow
            || this.hover.blocks.get(number) == Some(&true)
            // The original forgets this for quotes.
            || is_code && Pointer::of(cx).is_finger();
        let (markdown, copies) = (markdown.clone(), copies.clone());
        let button = icon_button(
            (name, label),
            icon,
            theme.colors.foreground_muted,
            place,
            sizing,
            theme,
        )
        .tooltip(Tooltip::new(label, Side::Bottom).small())
        .on_click(Box::new(move |_, _, cx| {
            markdown.update(cx, |markdown, cx| markdown.copy(number, &copies, cx));
        }));
        let (size, glyph) = (place.size(sizing), place.glyph(sizing));
        // The icon is at this distance, and not the button.
        let inset = px(GLYPH_INSET) - (size - glyph) / 2.;
        let button = if is_shown { button } else { button.hidden() };
        (point(inset + size, inset), button)
    }

    /// What links say about themselves now.
    pub(crate) fn tooltips(
        markdown: &Entity<Self>,
        window: &Window,
        cx: &App,
    ) -> Vec<(usize, impl IntoElement + use<>)> {
        let this = markdown.read(cx);
        let document = this.document.borrow();
        let Some(blocks) = document.blocks() else {
            return Vec::new();
        };
        let shown = this.tooltips.iter().filter_map(|(link, stage)| {
            let is_leaving = stage.read(cx).shown()?;
            let followed = this.followed(*link)?;
            let known = this.known.as_ref().and_then(|known| known(&followed, cx));
            let said = blocks
                .links
                .get(*link)?
                .written()
                .tooltip(known.as_deref())?;
            let tooltip = this.said(*link, said, window, cx);
            Some((
                *link,
                beside(Side::Top, px(6.), faded(tooltip, is_leaving)).at_start(),
            ))
        });
        shown.collect()
    }

    fn said(
        &self,
        link: usize,
        said: Said,
        window: &Window,
        cx: &App,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let is_both = said.title.is_some() && said.destination.is_some();
        let (_, line) = lines(window);
        let title = said.title.map(|title| {
            let title = div().text_color(colors.foreground).child(title);
            if is_both {
                title.font_weight(gpui::FontWeight::MEDIUM)
            } else {
                title
            }
        });
        let destination = said.destination.map(|destination| {
            let color = if is_both {
                colors.foreground_muted
            } else {
                colors.foreground
            };
            div().text_color(color).child(destination)
        });
        tooltip(self.name("link-tooltip", link), px(520.), theme)
            .flex()
            .flex_col()
            .gap(px(2.))
            .text_size(theme.font_sizes.sm)
            .line_height(line)
            .children(title)
            .children(destination)
    }
}

/// Goes back from the source of a diagram to its picture.
fn diagram_button(name: Name, act: Act, cx: &App) -> AnyElement {
    let colors = &cx.theme().colors;
    let icon = Icon::Workflow
        .draw(px(14.), Sizing::Pointer)
        .text_color(colors.foreground_muted)
        .group_hover(name.as_str().to_owned(), |style| {
            style.text_color(colors.foreground)
        });
    div()
        .group(name.as_str().to_owned())
        .named(name)
        .role(gpui::Role::Button)
        .aria_label("View diagram")
        .p_1()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(move |_, window, cx| act(window, cx))
        .child(icon)
        .into_any_element()
}

impl Render for Markdown {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.look_for_diagrams(cx);
        let style = Style::new(cx.theme(), self.choices.clone(), self.density);
        Sheet {
            markdown: cx.entity(),
            document: self.document.clone(),
            style: Rc::new(style),
        }
    }
}

#[cfg(feature = "driver")]
impl Markdown {
    /// The text as far as it is shown.
    pub fn source(&self) -> String {
        self.document.borrow().source().to_owned()
    }

    /// How far one of the wide tables is scrolled.
    pub fn scrolled(&self, table: usize) -> f32 {
        self.scrolls[table]
    }

    /// How much larger a diagram is than at first.
    pub fn diagram_scale(&self, number: usize, cx: &App) -> Option<f32> {
        self.diagrams.get(number)?.scale(cx)
    }

    /// For how long its moving pictures have been seen.
    pub fn moved_for(&self) -> Duration {
        self.elapsed
    }

    /// The middle of one of its pictures.
    pub fn picture_at(
        &self,
        number: usize,
        width: f32,
        window: &Window,
        cx: &App,
    ) -> Point<Pixels> {
        let style = Style::new(cx.theme(), self.choices.clone(), self.density);
        let page = self.document.borrow_mut().page(&style, width, window);
        page.pictures[number].item.area.bounds().center()
    }

    /// The middle of the left edge of a text, where it comes first.
    pub fn place_of(
        &self,
        said: &str,
        width: f32,
        window: &Window,
        cx: &App,
    ) -> Option<Point<Pixels>> {
        let style = Style::new(cx.theme(), self.choices.clone(), self.density);
        let page = self.document.borrow_mut().page(&style, width, window);
        page.texts.iter().map(|text| &text.item).find_map(|text| {
            let at = text.passage.text.find(said)?;
            let line = text.lines.iter().find(|line| line.range.contains(&at))?;
            let left =
                text.x + line.x + text.passage.letter_x(at) - text.passage.x(line.range.start);
            Some(point(px(left), px(text.y + line.top + line.height / 2.)))
        })
    }

    /// Where each piece of text is on each line, to compare it with the original: what it says, and
    /// its left, top, width and height.
    pub fn places(&self, width: f32, window: &Window, cx: &App) -> (f32, Vec<(String, [f32; 4])>) {
        let style = Style::new(cx.theme(), self.choices.clone(), self.density);
        let page = self.document.borrow_mut().page(&style, width, window);
        (page.height, page.places())
    }
}
