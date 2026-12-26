//! What is selected in the texts of a chat, also across several of them.

mod touch;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::{Rc, Weak};

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClipboardItem, Context, Entity, FocusHandle, HitboxBehavior, KeyBinding,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, actions,
    canvas, div, px,
};
use paseo_content::markdown::copy::{self, Plain, Spot};
use paseo_content::markdown::find::Query;
use paseo_content::markdown::{Kind, Node};

use super::document::Document;
use super::page::{Closest, Page};
use super::rows::Rows;
use crate::pointer::Pointer;
use crate::shortcut::Keyboard;

use self::touch::{Touch, hear_rest};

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

/// After everything in a text, also in what comes later.
const END: Spot = Spot {
    leaf: usize::MAX,
    at: 0,
};

/// A spot in one of the texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Caret {
    place: Place,
    spot: Spot,
}

/// Where a text has what somebody looks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    place: Place,
    range: Range<Spot>,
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
    Text(Weak<str>),
}

/// The same while it is looked at.
enum HeldContent {
    Markdown(Rc<RefCell<Document>>),
    Rows(Rc<Rows>),
    Text(Rc<str>),
}

impl Content {
    fn is_there(&self) -> bool {
        self.held().is_some()
    }

    fn held(&self) -> Option<HeldContent> {
        Some(match self {
            Self::Markdown(document) => HeldContent::Markdown(document.upgrade()?),
            Self::Rows(rows) => HeldContent::Rows(rows.upgrade()?),
            Self::Text(text) => HeldContent::Text(text.upgrade()?),
        })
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

impl From<&Rc<str>> for Content {
    fn from(text: &Rc<str>) -> Self {
        Self::Text(Rc::downgrade(text))
    }
}

struct Shown {
    content: Content,
    seen: Option<Seen>,
}

pub struct Selection {
    focus: FocusHandle,
    held: Option<Held>,
    is_dragging: bool,
    /// The press that is on its way here is for a text, though it is also for a button.
    is_wanted: bool,
    touch: Touch,
    texts: BTreeMap<Place, Shown>,
    /// The match that is marked.
    found: Option<Match>,
}

impl Selection {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            held: None,
            is_dragging: false,
            is_wanted: false,
            touch: Touch::default(),
            texts: BTreeMap::new(),
            found: None,
        }
    }

    /// Where a text has what somebody looks for, from its start to its end. Code of a tool and changes are not searched.
    pub fn matches(&self, place: Place, query: &Query) -> Vec<Match> {
        let text = self.texts.get(&place);
        let ranges = match text.and_then(|shown| shown.content.held()) {
            Some(HeldContent::Markdown(document)) => query.in_document(document.borrow().node()),
            Some(HeldContent::Text(text)) => {
                let spot = |at| Spot { leaf: 0, at };
                let ranges = query.in_text(&text).into_iter();
                ranges.map(|own| spot(own.start)..spot(own.end)).collect()
            }
            Some(HeldContent::Rows(_)) | None => Vec::new(),
        };
        let ranges = ranges.into_iter();
        ranges.map(|range| Match { place, range }).collect()
    }

    /// Marks only this match, or none.
    pub fn mark(&mut self, found: Option<Match>, cx: &mut Context<Self>) {
        if self.found != found {
            self.found = found;
            cx.notify();
        }
    }

    /// Where the letters of a match start in the window, from above. `None` if its text was not drawn last.
    pub fn top_of(&self, found: &Match) -> Option<Pixels> {
        let seen = self.texts.get(&found.place)?.seen.as_ref()?;
        Some(seen.bounds.top() + px(seen.page.top_of(found.range.start)?))
    }

    pub(crate) fn found_in(&self, place: Place) -> Option<Range<Spot>> {
        let found = self.found.as_ref().filter(|found| found.place == place);
        found.map(|found| found.range.clone())
    }

    /// Call this when the mouse goes down on a text inside a button, which would get the press alone otherwise.
    pub fn want_press(&mut self) {
        self.is_wanted = true;
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.is_dragging = false;
        if self.held.take().is_some() {
            cx.notify();
        }
    }

    /// What copying gives now. A part of one message is Markdown again. When there is anything else, only the letters are
    /// copied.
    pub fn copied(&self) -> Option<String> {
        let selected = self.selected()?;
        let is_one_message = selected.iter().all(|(message, content, _)| {
            *message == selected[0].0 && matches!(content, HeldContent::Markdown(_))
        });
        if is_one_message {
            return copied_markdown(&selected);
        }
        letters_of(selected)
    }

    /// Only the letters of what is selected.
    fn letters(&self) -> Option<String> {
        letters_of(self.selected()?)
    }

    fn selected(&self) -> Option<Vec<Selected>> {
        let range = self.held.as_ref()?.range();
        let selected = self.texts.iter().filter_map(|(place, shown)| {
            let selected = within(&range, *place)?;
            Some((place.message, shown.content.held()?, selected))
        });
        Some(selected.collect())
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
                if caret.place == place && caret.spot != END {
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
            Closest::Whole {
                start,
                end,
                is_after,
            } => {
                let spots = match (unit, is_after) {
                    (Unit::Letter, false) => start..start,
                    (Unit::Letter, true) => end..end,
                    (Unit::Word | Unit::Line, _) => start..end,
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
                match content.held() {
                    Some(HeldContent::Rows(rows)) => {
                        spots.end = rows.line_end(spots.start.leaf);
                    }
                    // With the line break after it.
                    Some(HeldContent::Text(text)) if spots.end.at < text.len() => {
                        spots.end.at += 1;
                    }
                    _ => {}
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
        let is_finger = Pointer::of(cx).is_finger();
        if is_finger && event.click_count <= 1 && self.tap(event.position, &at, cx) {
            return;
        }
        self.touch = Touch::after_press(is_finger);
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

/// What is selected of a text, and in which message that is.
type Selected = (usize, HeldContent, Range<Spot>);

fn letters_of(selected: Vec<Selected>) -> Option<String> {
    let mut plain = Plain::default();
    for (_, content, range) in selected {
        match content {
            HeldContent::Markdown(document) => plain.document(document.borrow().node(), range),
            HeldContent::Rows(rows) => plain.text(&rows.copied(range)),
            HeldContent::Text(text) => plain.text(part_of(&text, range)),
        }
    }
    plain.finish()
}

/// The parts of a message are one text.
fn copied_markdown(parts: &[Selected]) -> Option<String> {
    let mut whole = Node::new(Kind::Document);
    let mut range: Option<Range<Spot>> = None;
    for (_, content, selected) in parts {
        let HeldContent::Markdown(document) = content else {
            continue;
        };
        let end = Spot {
            leaf: selected.end.leaf.saturating_add(copy::count_leaves(&whole)),
            ..selected.end
        };
        let start = range.map_or(selected.start, |range| range.start);
        range = Some(start..end);
        let document = document.borrow();
        whole
            .children
            .extend(document.node().children.iter().cloned());
    }
    copy::selection(&whole, range?)
}

/// What is selected of a text without Markdown.
fn part_of(text: &str, selected: Range<Spot>) -> &str {
    let place = |spot: Spot| if spot.leaf > 0 { text.len() } else { spot.at };
    text.get(place(selected.start)..place(selected.end))
        .unwrap_or_default()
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
    let end = if place == range.end.place {
        range.end.spot
    } else {
        END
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
    let resting = selection.clone();
    let start = canvas(
        move |bounds, window, cx| {
            first.update(cx, |selection, _| selection.start_frame());
            window.insert_hitbox(bounds, HitboxBehavior::Normal)
        },
        move |_, hitbox, window, _| hear_rest(&resting, hitbox, window),
    );
    let placed = selection.clone();
    // Also outside of the texts, until the button comes up.
    let follow = canvas(
        move |_, window, cx| touch::place(&placed, window, cx),
        move |_, tools, window, cx| {
            tools.paint(&last, window, cx);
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
            let is_wanted =
                pressed.update(cx, |selection, _| std::mem::take(&mut selection.is_wanted));
            if is_taken && !is_wanted {
                return pressed.update(cx, Selection::clear);
            }
            pressed.update(cx, |selection, cx| selection.press(event, window, cx));
        })
        .child(start.absolute().inset_0())
        .child(child)
        .child(follow.absolute())
}
