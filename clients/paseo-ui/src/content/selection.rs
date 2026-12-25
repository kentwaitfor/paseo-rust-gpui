//! What is selected in the texts of a chat, also across several of them.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::{Rc, Weak};

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClipboardItem, Context, Entity, FocusHandle, KeyBinding, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, actions, canvas, div,
};
use paseo_content::markdown::copy::{self, Spot};
use paseo_content::markdown::{Kind, Node};

use super::document::Document;
use super::page::{Closest, Page};
use super::rows::Rows;
use crate::shortcut::Keyboard;

actions!(content, [Copy]);

pub(super) const CONTEXT: &str = "Content";

pub(crate) fn init(keyboard: Keyboard, cx: &mut App) {
    let copy = match keyboard {
        Keyboard::Mac => "cmd-c",
        Keyboard::Other => "ctrl-c",
    };
    cx.bind_keys([KeyBinding::new(copy, Copy, Some(CONTEXT))]);
}

/// Where a text is in a chat. A long message is in several parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Place {
    pub message: usize,
    pub part: usize,
}

/// A spot in one of the texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Caret {
    place: Place,
    spot: Spot,
}

/// How much a selection grows at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Letter,
    Word,
    Line,
}

#[derive(Debug, Clone)]
struct Held {
    unit: Unit,
    /// Where it started, and what the mouse is on now.
    anchor: Range<Caret>,
    head: Range<Caret>,
}

impl Held {
    fn range(&self) -> Range<Caret> {
        self.anchor.start.min(self.head.start)..self.anchor.end.max(self.head.end)
    }
}

/// How a text was drawn last.
pub(crate) struct Seen {
    pub bounds: Bounds<Pixels>,
    /// The part that is not cut off.
    pub visible: Bounds<Pixels>,
    pub page: Rc<Page>,
    /// How far each wide table is scrolled.
    pub scrolls: Vec<f32>,
}

/// What can be selected.
#[derive(Clone)]
pub(crate) enum Content {
    Markdown(Weak<RefCell<Document>>),
    Rows(Weak<Rows>),
}

impl Content {
    fn is_there(&self) -> bool {
        match self {
            Self::Markdown(document) => document.strong_count() > 0,
            Self::Rows(rows) => rows.strong_count() > 0,
        }
    }
}

impl From<&Rc<RefCell<Document>>> for Content {
    fn from(document: &Rc<RefCell<Document>>) -> Self {
        Self::Markdown(Rc::downgrade(document))
    }
}

impl From<&Rc<Rows>> for Content {
    fn from(rows: &Rc<Rows>) -> Self {
        Self::Rows(Rc::downgrade(rows))
    }
}

struct Shown {
    content: Content,
    seen: Option<Seen>,
}

/// What is copied of a message, or of something else.
enum Copied {
    Message(usize, Node, Range<Spot>),
    Rows(String),
}

pub struct Selection {
    focus: FocusHandle,
    held: Option<Held>,
    is_dragging: bool,
    texts: BTreeMap<Place, Shown>,
}

impl Selection {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            held: None,
            is_dragging: false,
            texts: BTreeMap::new(),
        }
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.is_dragging = false;
        if self.held.take().is_some() {
            cx.notify();
        }
    }

    /// What copying gives now.
    pub fn copied(&self) -> Option<String> {
        let range = self.held.as_ref()?.range();
        let mut parts: Vec<Copied> = Vec::new();
        for (place, shown) in &self.texts {
            let Some(selected) = within(&range, *place) else {
                continue;
            };
            let document = match &shown.content {
                Content::Markdown(document) => document.upgrade(),
                Content::Rows(rows) => {
                    parts.extend(
                        rows.upgrade()
                            .map(|rows| Copied::Rows(rows.copied(selected))),
                    );
                    continue;
                }
            };
            let Some(document) = document else {
                continue;
            };
            let document = document.borrow();
            let node = document.node();
            match parts.last_mut() {
                // The parts of a message are one text.
                Some(Copied::Message(message, whole, range)) if *message == place.message => {
                    let before = copy::count_leaves(whole);
                    range.end = Spot {
                        leaf: selected.end.leaf.saturating_add(before),
                        ..selected.end
                    };
                    whole.children.extend(node.children.iter().cloned());
                }
                _ => {
                    let mut whole = Node::new(Kind::Document);
                    whole.children.clone_from(&node.children);
                    parts.push(Copied::Message(place.message, whole, selected));
                }
            }
        }
        let mut copied: Option<String> = None;
        let mut is_after_message = false;
        for part in parts {
            let (is_message, part) = match part {
                Copied::Message(_, node, range) => (true, copy::selection(&node, range)),
                Copied::Rows(text) => (false, Some(text).filter(|text| !text.is_empty())),
            };
            let Some(part) = part else {
                continue;
            };
            match &mut copied {
                Some(copied) => {
                    let is_between_messages = is_after_message && is_message;
                    copied.push_str(if is_between_messages { "\n\n" } else { "\n" });
                    copied.push_str(&part);
                }
                None => copied = Some(part),
            }
            is_after_message = is_message;
        }
        copied
    }

    /// What is selected of a text.
    pub(crate) fn within(&self, place: Place) -> Option<Range<Spot>> {
        within(&self.held.as_ref()?.range(), place)
    }

    /// The leaves of a text that the selection starts or ends in.
    pub(crate) fn leaves_at_edges(&self, place: Place) -> Vec<usize> {
        let carets = self
            .held
            .iter()
            .flat_map(|held| [&held.anchor, &held.head])
            .flat_map(|range| [range.start, range.end]);
        let mut leaves: Vec<_> = carets
            .filter(|caret| caret.place == place)
            .map(|caret| caret.spot.leaf)
            .collect();
        leaves.dedup();
        leaves
    }

    /// Takes the selection out of leaves that say something else now. As in a browser, what started or ended in one of
    /// them does so at its start then.
    pub(crate) fn leave(&mut self, place: Place, changed: &[usize], cx: &mut Context<Self>) {
        let moved = |edge: Spot| {
            let at = if changed.contains(&edge.leaf) {
                0
            } else {
                edge.at
            };
            Spot { at, ..edge }
        };
        self.move_edges(place, moved, cx);
    }

    /// Tells where what started or ended in a text does so now.
    pub(crate) fn move_edges(
        &mut self,
        place: Place,
        moved: impl Fn(Spot) -> Spot,
        cx: &mut Context<Self>,
    ) {
        let Some(held) = &mut self.held else {
            return;
        };
        let mut is_changed = false;
        for range in [&mut held.anchor, &mut held.head] {
            for caret in [&mut range.start, &mut range.end] {
                if caret.place == place {
                    let spot = moved(caret.spot);
                    is_changed |= spot != caret.spot;
                    caret.spot = spot;
                }
            }
        }
        if is_changed {
            cx.notify();
        }
    }

    pub(crate) fn add(&mut self, place: Place, content: Content) {
        let seen = None;
        self.texts.insert(place, Shown { content, seen });
    }

    pub(crate) fn show(&mut self, place: Place, content: Content, seen: Seen) {
        let seen = Some(seen);
        self.texts.insert(place, Shown { content, seen });
    }

    /// Nothing is drawn yet in this frame.
    fn start_frame(&mut self) {
        self.texts.retain(|_, shown| shown.content.is_there());
        for shown in self.texts.values_mut() {
            shown.seen = None;
        }
    }

    /// What is closest to a place in the window.
    fn at(&self, point: Point<Pixels>, unit: Unit) -> Option<Range<Caret>> {
        let seen = self
            .texts
            .iter()
            .filter_map(|(place, shown)| Some((place, &shown.content, shown.seen.as_ref()?)));
        let distance = |(_, _, seen): &(&Place, &Content, &Seen)| {
            let (top, bottom) = (seen.visible.top(), seen.visible.bottom());
            f32::from((top - point.y).max(point.y - bottom)).max(0.)
        };
        let (place, content, seen) = seen.min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        let point = point - seen.bounds.origin;
        let caret = |spot| Caret {
            place: *place,
            spot,
        };
        let closest = seen
            .page
            .closest(point.x.into(), point.y.into(), &seen.scrolls)?;
        let (text, letter, is_after) = match closest {
            Closest::Letter {
                text,
                letter,
                is_after,
            } => (text, letter, is_after),
            Closest::Picture { origin, is_after } => {
                let end = Spot { at: 1, ..origin };
                let spots = match (unit, is_after) {
                    (Unit::Letter, false) => origin..origin,
                    (Unit::Letter, true) => end..end,
                    (Unit::Word | Unit::Line, _) => origin..end,
                };
                return Some(caret(spots.start)..caret(spots.end));
            }
        };
        let passage = &seen.page.texts[text].item.passage;
        let spots = |range: Range<usize>| {
            let last = passage.text[range.clone()].char_indices().next_back();
            let start = passage.spot(range.start, false);
            let end = last.map_or(start, |(at, _)| passage.spot(range.start + at, true));
            start..end
        };
        let spots = match unit {
            Unit::Letter => {
                let spot = passage.spot(letter, is_after);
                spot..spot
            }
            Unit::Word => spots(passage.word(letter)),
            Unit::Line => {
                let mut spots = spots(passage.whole_line(letter));
                if let Content::Rows(rows) = content
                    && let Some(rows) = rows.upgrade()
                {
                    spots.end = rows.line_end(spots.start.leaf);
                }
                spots
            }
        };
        Some(caret(spots.start)..caret(spots.end))
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let unit = match event.click_count {
            0 | 1 => Unit::Letter,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        let Some(at) = self.at(event.position, unit) else {
            return;
        };
        self.is_dragging = true;
        match &mut self.held {
            Some(held) if event.modifiers.shift && unit == Unit::Letter => held.head = at,
            held => {
                *held = Some(Held {
                    unit,
                    anchor: at.clone(),
                    head: at,
                })
            }
        }
        cx.notify();
    }

    fn drag(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(unit) = self.held.as_ref().map(|held| held.unit) else {
            return;
        };
        if let Some(at) = self.at(to, unit)
            && let Some(held) = &mut self.held
            && held.head != at
        {
            held.head = at;
            cx.notify();
        }
    }
}

fn within(range: &Range<Caret>, place: Place) -> Option<Range<Spot>> {
    if range.is_empty() || place < range.start.place || place > range.end.place {
        return None;
    }
    let start = if place == range.start.place {
        range.start.spot
    } else {
        Spot::default()
    };
    let everything = Spot {
        leaf: usize::MAX,
        at: 0,
    };
    let end = if place == range.end.place {
        range.end.spot
    } else {
        everything
    };
    Some(start..end)
}

/// Lets people select in all texts in `child` that have this selection.
pub fn selectable(
    selection: &Entity<Selection>,
    child: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    let focus = &selection.read(cx).focus;
    let own = focus.clone();
    let (first, last) = (selection.clone(), selection.clone());
    let start = canvas(
        move |_, _, cx| first.update(cx, |selection, _| selection.start_frame()),
        |_, (), _, _| {},
    );
    // Also outside of the texts, until the button comes up.
    let follow = canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            let selection = last.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() && selection.read(cx).is_dragging {
                    selection.update(cx, |selection, cx| match event.pressed_button {
                        Some(MouseButton::Left) => selection.drag(event.position, cx),
                        _ => selection.is_dragging = false,
                    });
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && event.button == MouseButton::Left {
                    last.update(cx, |selection, _| selection.is_dragging = false);
                }
            });
        },
    );
    let copying = selection.clone();
    let pressed = selection.clone();
    div()
        .size_full()
        .track_focus(focus)
        .key_context(CONTEXT)
        .on_action(move |_: &Copy, _, cx| {
            if let Some(text) = copying.read(cx).copied() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
        })
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            // A button or a field among the texts has taken the focus.
            let is_taken = window.default_prevented() && !own.is_focused(window);
            if is_taken {
                return pressed.update(cx, Selection::clear);
            }
            pressed.update(cx, |selection, cx| selection.press(event, window, cx));
        })
        .child(start.absolute())
        .child(child)
        .child(follow.absolute())
}
