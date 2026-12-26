//! Selecting with a finger, as in a text of iOS.
//!
//! A finger that rests on a text selects the word, and more words when it moves. Then the selection has a handle at each
//! end, and a bar says what can be done with it. Paseo gets all this from the system, or from the browser on a phone.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Entity, Hitbox, HitboxBehavior,
    LongPressEvent, Pixels, Point, SharedString, TouchDragEvent, TouchPhase, Window, div, fill,
    point, px, size,
};

use super::{Caret, Content, END, Held, Selection, Shown, Unit};
use crate::floating::{Align, Side, Spot, draw_beside};
use crate::names::{Name, Named};
use crate::popup::frame;
use crate::theme::ActiveTheme;

pub const BAR: Name = Name::new("selection-bar");
pub const COPY: Name = Name::new("selection-copy");
pub const COPY_MARKDOWN: Name = Name::new("selection-copy-markdown");
pub const SELECT_ALL: Name = Name::new("selection-select-all");

/// In a browser Paseo turns whatever is copied into Markdown. On an iPhone there is another button for this.
const COPIES_LETTERS: bool = cfg!(not(target_family = "wasm"));

const STEM: Pixels = px(2.);
const KNOB: Pixels = px(12.);
/// How far around a handle a finger still takes it.
const REACH: Pixels = px(22.);
const BAR_HEIGHT: Pixels = px(44.);
const BAR_SPOT: Spot = Spot {
    side: Side::Top,
    align: Align::Center,
    // Not over the handles.
    distance: px(16.),
    margin: px(8.),
    turns: true,
    uncounted: px(0.),
};

/// What fingers do with the selection.
#[derive(Debug, Default)]
pub(super) struct Touch {
    /// A finger made the selection.
    is_there: bool,
    is_down: bool,
    hides_bar: bool,
    /// From the finger to the middle of the end that it moves.
    offset: Option<Point<Pixels>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    First,
    Last,
}

/// A handle, and where it is: a line as high as the one of the text, and as wide as nothing.
#[derive(Clone)]
struct Handle {
    end: End,
    line: Bounds<Pixels>,
    hitbox: Hitbox,
}

/// Where the selection can be seen.
struct Sight {
    first: Option<Bounds<Pixels>>,
    last: Option<Bounds<Pixels>>,
    all: Bounds<Pixels>,
}

impl Touch {
    pub(super) fn after_press(is_finger: bool) -> Self {
        Self {
            is_there: is_finger,
            ..Self::default()
        }
    }
}

impl Selection {
    fn is_on_text(&self, at: Point<Pixels>) -> bool {
        self.texts.values().any(|shown| {
            let seen = shown.seen.as_ref();
            seen.is_some_and(|seen| seen.visible.contains(&at))
        })
    }

    fn rest(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let word = self.at(at, Unit::Word).filter(|_| self.is_on_text(at));
        let Some(word) = word else {
            return false;
        };
        window.focus(&self.focus, cx);
        self.is_dragging = false;
        self.held = Some(Held {
            unit: Unit::Word,
            anchor: word.clone(),
            head: word,
        });
        self.touch = Touch {
            is_there: true,
            is_down: true,
            ..Touch::default()
        };
        cx.notify();
        true
    }

    fn lift(&mut self, cx: &mut Context<Self>) {
        self.touch.is_down = false;
        self.touch.offset = None;
        cx.notify();
    }

    /// A tap on what is selected shows the bar again, or takes it away.
    pub(super) fn tap(
        &mut self,
        finger: Point<Pixels>,
        at: &Range<Caret>,
        cx: &mut Context<Self>,
    ) -> bool {
        let range = self.held.as_ref().map(Held::range);
        let is_inside = range.is_some_and(|range| {
            !range.is_empty() && range.start <= at.start && at.end <= range.end
        });
        if is_inside && self.touch.is_there && self.is_on_text(finger) {
            self.touch.hides_bar = !self.touch.hides_bar;
            cx.notify();
            return true;
        }
        false
    }

    fn take(&mut self, handle: &Handle, finger: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(held) = &mut self.held else {
            return;
        };
        let Range { start, end } = held.range();
        let (anchor, head) = match handle.end {
            End::First => (end, start),
            End::Last => (start, end),
        };
        *held = Held {
            unit: Unit::Letter,
            anchor: anchor..anchor,
            head: head..head,
        };
        self.touch.is_down = true;
        self.touch.hides_bar = false;
        self.touch.offset = Some(handle.line.center() - finger);
        cx.notify();
    }

    /// At least one letter stays selected.
    fn move_end(&mut self, finger: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(offset) = self.touch.offset else {
            return;
        };
        let at = self.at(finger + offset, Unit::Letter);
        if let Some(at) = at
            && let Some(held) = &mut self.held
            && held.head != at
            && held.anchor != at
        {
            held.head = at;
            cx.notify();
        }
    }

    /// Everything in the messages that something is selected of.
    fn select_all(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.held.as_ref().map(Held::range) else {
            return;
        };
        let messages = range.start.place.message..=range.end.place.message;
        let mut places = self.texts.keys().copied();
        let mut own = places
            .by_ref()
            .filter(|place| messages.contains(&place.message));
        let Some(first) = own.next() else {
            return;
        };
        let last = own.last().unwrap_or(first);
        let start = Caret {
            place: first,
            spot: Default::default(),
        };
        let end = Caret {
            place: last,
            spot: END,
        };
        self.held = Some(Held {
            unit: Unit::Letter,
            anchor: start..start,
            head: end..end,
        });
        cx.notify();
    }

    fn sight(&self) -> Option<Sight> {
        let range = self.held.as_ref()?.range();
        if range.is_empty() || !self.touch.is_there {
            return None;
        }
        let texts = self.texts.range(range.start.place..=range.end.place);
        let seen = texts.filter_map(|(place, shown)| Some((*place, shown.seen.as_ref()?)));
        let visible = seen.map(|(_, seen)| seen.visible);
        let visible = visible.reduce(|all, part| all.union(&part))?;
        let first = self.texts.get(&range.start.place);
        let first = first.and_then(|shown| line(shown, range.start, End::First));
        // Where nothing of a text is selected, the one before it has the end.
        let texts = self.texts.range(range.start.place..=range.end.place).rev();
        let mut last = None;
        for (place, shown) in texts {
            let spot = if *place == range.end.place {
                range.end.spot
            } else {
                END
            };
            let caret = Caret {
                place: *place,
                spot,
            };
            last = line(shown, caret, End::Last);
            if last.is_some() || shown.seen.is_none() {
                break;
            }
        }
        let mut all = visible;
        if let Some((line, _)) = first {
            all = Bounds::from_corners(
                point(all.left(), line.top().max(all.top())),
                all.bottom_right(),
            );
        }
        if let Some((line, _)) = last {
            let bottom = line.bottom().min(all.bottom());
            all = Bounds::from_corners(all.origin, point(all.right(), bottom));
        }
        if let (Some((first, _)), Some((last, _))) = (first, last)
            && first.top() == last.top()
        {
            all.origin.x = first.left();
            all.size.width = last.left() - first.left();
        }
        let in_sight = |line: Option<(Bounds<Pixels>, bool)>| {
            line.filter(|(_, is_seen)| *is_seen).map(|(line, _)| line)
        };
        Some(Sight {
            first: in_sight(first),
            last: in_sight(last),
            all,
        })
    }

    /// What each button of the bar does.
    fn choose(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let copied = match choice {
            Choice::Copy if COPIES_LETTERS => self.letters(),
            Choice::Copy | Choice::CopyMarkdown => self.copied(),
            Choice::SelectAll => return self.select_all(cx),
        };
        if let Some(text) = copied {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        self.touch.hides_bar = true;
        cx.notify();
    }

    fn choices(&self) -> Vec<Choice> {
        let range = self.held.as_ref().map(Held::range);
        let is_markdown = range.is_some_and(|range| {
            let mut texts = self.texts.range(range.start.place..=range.end.place);
            range.start.place.message == range.end.place.message
                && texts.all(|(_, shown)| matches!(shown.content, Content::Markdown(_)))
        });
        let mut choices = vec![Choice::Copy, Choice::SelectAll];
        if COPIES_LETTERS && is_markdown {
            choices.push(Choice::CopyMarkdown);
        }
        choices
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Copy,
    SelectAll,
    CopyMarkdown,
}

impl Choice {
    fn said(self) -> (Name, SharedString) {
        match self {
            Self::Copy => (COPY, "Copy".into()),
            Self::SelectAll => (SELECT_ALL, "Select All".into()),
            Self::CopyMarkdown => (COPY_MARKDOWN, "Copy as Markdown".into()),
        }
    }
}

/// Where the selection starts or ends in the window, and whether that can be seen. `None` if that is not in the text.
fn line(shown: &Shown, caret: Caret, end: End) -> Option<(Bounds<Pixels>, bool)> {
    let seen = shown.seen.as_ref()?;
    let edge = seen
        .page
        .edge(caret.spot, end == End::Last, &seen.scrolls)?;
    let line = edge.line.bounds() + seen.bounds.origin;
    let table = edge.table.map(|table| table.bounds() + seen.bounds.origin);
    let within = |area: Bounds<Pixels>| {
        let middle = line.center();
        // The end of a line may be right at the edge.
        area.left() - px(1.) <= middle.x
            && middle.x <= area.right() + px(1.)
            && area.top() <= middle.y
            && middle.y <= area.bottom()
    };
    Some((line, within(seen.visible) && table.is_none_or(within)))
}

/// Hears a finger that rests on a text. Whatever is in front of the texts comes first.
pub(super) fn hear_rest(selection: &Entity<Selection>, hitbox: Hitbox, window: &mut Window) {
    let selection = selection.clone();
    window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
        if event.phase == TouchPhase::Started {
            if phase.bubble()
                && hitbox.is_hovered(window)
                && selection.update(cx, |own, cx| own.rest(event.position, window, cx))
            {
                cx.stop_propagation();
                window.prevent_default();
            }
            return;
        }
        if !phase.capture() || !selection.read(cx).touch.is_down {
            return;
        }
        selection.update(cx, |own, cx| match event.phase {
            TouchPhase::Moved => own.drag(event.position, cx),
            _ => own.lift(cx),
        });
    });
}

/// The handles and the bar of a selection.
pub(super) struct Tools(Vec<Handle>);

/// Call it when all texts have been placed.
pub(super) fn place(selection: &Entity<Selection>, window: &mut Window, cx: &mut App) -> Tools {
    let own = selection.read(cx);
    let Some(sight) = own.sight() else {
        return Tools(Vec::new());
    };
    let shows_bar = !own.touch.is_down && !own.touch.hides_bar && sight.all.size.height > px(0.);
    let choices = own.choices();
    let ends = [(End::First, sight.first), (End::Last, sight.last)];
    let handles = ends.into_iter().filter_map(|(end, line)| {
        let line = line?;
        let (above, below) = match end {
            End::First => (REACH, px(0.)),
            End::Last => (px(0.), REACH),
        };
        let area = Bounds::from_corners(
            point(line.left() - REACH, line.top() - above),
            point(line.left() + REACH, line.bottom() + below),
        );
        let hitbox = window.insert_hitbox(area, HitboxBehavior::Normal);
        Some(Handle { end, line, hitbox })
    });
    let handles = handles.collect();
    if shows_bar {
        let bar = bar(selection, choices, cx);
        draw_beside(BAR_SPOT, sight.all, bar, window, cx);
    }
    Tools(handles)
}

impl Tools {
    pub(super) fn paint(self, selection: &Entity<Selection>, window: &mut Window, cx: &App) {
        // It also has to hear the finger that goes on after its handle went out of sight.
        if self.0.is_empty() && !selection.read(cx).touch.is_down {
            return;
        }
        let color = cx.theme().colors.accent_bright;
        for Handle { end, line, .. } in &self.0 {
            let stem = Bounds::new(
                line.origin - point(STEM / 2., px(0.)),
                size(STEM, line.size.height),
            );
            let knob = match end {
                End::First => line.top() - KNOB + STEM,
                End::Last => line.bottom() - STEM,
            };
            let knob = Bounds::new(point(line.left() - KNOB / 2., knob), size(KNOB, KNOB));
            window.paint_quad(fill(stem, color));
            window.paint_quad(fill(knob, color).corner_radii(KNOB / 2.));
        }
        let (selection, handles) = (selection.clone(), self.0);
        window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
            if event.phase == TouchPhase::Started {
                let near = handles
                    .iter()
                    .filter(|handle| phase.bubble() && handle.hitbox.is_hovered(window));
                let away = |handle: &Handle| (handle.line.center() - event.position).magnitude();
                let nearest = near.min_by(|a, b| away(a).total_cmp(&away(b)));
                if let Some(handle) = nearest {
                    selection.update(cx, |own, cx| own.take(handle, event.position, cx));
                    cx.stop_propagation();
                    window.prevent_default();
                }
                return;
            }
            if !phase.capture() || selection.read(cx).touch.offset.is_none() {
                return;
            }
            selection.update(cx, |own, cx| match event.phase {
                TouchPhase::Moved => own.move_end(event.position, cx),
                _ => own.lift(cx),
            });
        });
    }
}

fn bar(selection: &Entity<Selection>, choices: Vec<Choice>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let buttons = choices.into_iter().enumerate().map(|(at, choice)| {
        let (name, label) = choice.said();
        let selection = selection.clone();
        div()
            .named(name)
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .h_full()
            .px_3()
            .flex()
            .items_center()
            .when(at > 0, |button| {
                button.border_l_1().border_color(theme.colors.border)
            })
            .active(|button| button.bg(theme.colors.surface2))
            .on_click(move |_, _, cx| selection.update(cx, |own, cx| own.choose(choice, cx)))
            .child(label)
    });
    frame(BAR, theme.colors.surface1, theme)
        .flex_row()
        .h(BAR_HEIGHT)
        .text_size(theme.font_sizes.sm)
        .text_color(theme.colors.foreground)
        .whitespace_nowrap()
        .children(buttons)
        .into_any_element()
}
