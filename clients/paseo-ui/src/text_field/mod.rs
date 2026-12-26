//! A field to write in, with one line or several. It draws only the text, the caret and what is
//! selected. A border, a label and what is wrong belong to the form around it.
//!
//! GPUI has none, so this does what a text field of the system or of a browser does: the keys of
//! each system, the mouse, the clipboard, undo, and input methods such as those for Japanese.
//! [`Edited`] holds the text and knows nothing of a screen, and [`Rows`] knows where each
//! character is.

mod edited;
mod input;
mod keys;
mod mouse;
mod rows;
mod surface;

pub(crate) use edited::utf16;

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClipboardEntry, ClipboardItem, Context, CursorStyle, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, KeyDownEvent, Keystroke, MouseButton, Pixels, Point,
    Role, SharedString, Subscription, Task, TextInputAction, Window, div, point, px,
};

use self::edited::{Direction, Edited, Step};
use self::keys::{Act, Goal, act};
use self::rows::{Rows, Spot};
use self::surface::Surface;
use crate::names::{Name, Named};
use crate::shortcut::Keyboard;
use crate::shortcuts::TEXT_FIELD;

/// What a field is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Several lines. It is as high as its text, between these two heights.
    Lines { least: Pixels, most: Pixels },
    /// Several lines. It is as high as the area that it is in.
    Page,
    /// One line. Return is told to the owner, and a line break that is pasted becomes a space.
    Line,
    /// One line that shows dots. It can't be copied, and nobody hears it, unless it is revealed.
    Secret { is_revealed: bool },
}

impl Kind {
    fn has_lines(self) -> bool {
        matches!(self, Self::Lines { .. } | Self::Page)
    }

    fn is_hidden(self) -> bool {
        self == Self::Secret { is_revealed: false }
    }
}

/// How the keyboard of a phone helps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Help {
    /// It corrects and suggests words, and starts sentences with a capital.
    pub knows_words: bool,
    /// What its Return key says.
    pub action: TextInputAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextFieldEvent {
    /// The user changed the text.
    Changed,
    /// The caret or the selection moved without a change of the text.
    Moved,
    /// Return in a field with one line.
    Return,
    /// Something else than text was pasted.
    Pasted(Vec<ClipboardEntry>),
    Focused,
    Blurred,
}

/// Hears a key before the field does. True if the field shall not have it.
type OnKey = Rc<dyn Fn(&Keystroke, &mut Window, &mut App) -> bool>;

/// How much a drag of the mouse selects at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grain {
    Letter,
    Word,
    Line,
}

/// The mouse is down and selects.
struct Drag {
    grain: Grain,
    /// What the press itself selected. It stays selected.
    from: Range<usize>,
}

pub struct TextField {
    name: Name,
    label: SharedString,
    kind: Kind,
    placeholder: SharedString,
    help: Help,
    is_disabled: bool,
    selects_all_on_focus: bool,
    /// In the units of UTF-16.
    most: Option<usize>,
    has_pale_placeholder: bool,
    is_at_end: bool,
    on_key: Option<OnKey>,
    edited: Edited,
    /// What is drawn of the text.
    shown: SharedString,
    focus: FocusHandle,
    /// As it was drawn last.
    rows: Option<Rows>,
    place: Bounds<Pixels>,
    /// How far the text is moved up and to the left.
    scrolled: Point<Pixels>,
    /// The caret has moved and has to be seen.
    follows_caret: bool,
    /// The caret is at the end of a row, not at the start of the next one.
    ends_row: bool,
    /// Where the caret wants to be while it goes up and down through shorter rows.
    wanted_x: Option<Pixels>,
    drag: Option<Drag>,
    is_caret_lit: bool,
    _blink: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

const BLINK: Duration = Duration::from_millis(500);

impl EventEmitter<TextFieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextField {
    /// `label` is what a screen reader calls it.
    pub fn new(
        name: Name,
        label: impl Into<SharedString>,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let subscriptions = [
            cx.on_focus(&focus, window, Self::get_focus),
            cx.on_blur(&focus, window, Self::lose_focus),
            cx.observe_window_activation(window, |field, window, cx| {
                field.light_caret(window, cx);
            }),
        ];
        Self {
            name,
            label: label.into(),
            kind,
            placeholder: SharedString::default(),
            help: Help::default(),
            is_disabled: false,
            selects_all_on_focus: false,
            most: None,
            has_pale_placeholder: true,
            is_at_end: false,
            on_key: None,
            edited: Edited::default(),
            shown: SharedString::default(),
            focus,
            rows: None,
            place: Bounds::default(),
            scrolled: Point::default(),
            follows_caret: false,
            ends_row: false,
            wanted_x: None,
            drag: None,
            is_caret_lit: false,
            _blink: None,
            _subscriptions: subscriptions,
        }
    }

    #[must_use]
    pub fn help(mut self, help: Help) -> Self {
        self.help = help;
        self
    }

    /// Selects everything whenever the field gets the focus, for text that is replaced as a whole.
    #[must_use]
    pub fn select_all_on_focus(mut self) -> Self {
        self.selects_all_on_focus = true;
        self
    }

    /// Its text stands at the end of the line, as numbers do. This is for a field with one line that
    /// says nothing while it is empty.
    #[must_use]
    pub fn at_end(mut self) -> Self {
        self.is_at_end = true;
        self
    }

    /// The user can't write more than this, counted as browsers do. The rest is left out.
    #[must_use]
    pub const fn at_most(mut self, units: usize) -> Self {
        self.most = Some(units);
        self
    }

    /// Makes what it says while it is empty easier to read, as Paseo does everywhere but in the box
    /// for messages.
    #[must_use]
    pub fn clear_placeholder(mut self) -> Self {
        self.has_pale_placeholder = false;
        self
    }

    /// Hears each key before the field does, unless an input method needs it. True keeps it from the
    /// field. The field can be changed there.
    #[must_use]
    pub fn on_key(
        mut self,
        hear: impl Fn(&Keystroke, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.on_key = Some(Rc::new(hear));
        self
    }

    /// What it says while it is empty.
    pub fn set_placeholder(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        if self.placeholder != text {
            self.placeholder = text;
            cx.notify();
        }
    }

    /// Also shows or hides a secret.
    pub fn set_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if self.kind != kind {
            // Its height is another one.
            self.follows_caret |= (self.kind == Kind::Page) != (kind == Kind::Page);
            self.kind = kind;
            self.show(cx);
        }
    }

    /// It can still be read and copied then.
    pub fn set_disabled(&mut self, is_disabled: bool, cx: &mut Context<Self>) {
        self.is_disabled = is_disabled;
        cx.notify();
    }

    pub fn text(&self) -> &str {
        self.edited.text()
    }

    /// What is selected, in bytes. It is empty where the caret is.
    pub fn selection(&self) -> Range<usize> {
        self.edited.selected()
    }

    /// An input method has not finished. What the text says can still change.
    pub fn is_composing(&self) -> bool {
        self.edited.composing().is_some()
    }

    /// How many rows the text took when it was drawn last.
    pub fn row_count(&self) -> usize {
        self.rows.as_ref().map_or(1, Rows::count)
    }

    /// Starts anew with this text and the caret at its end. It can't be undone and tells nobody.
    pub fn set_text(&mut self, text: &str, window: &Window, cx: &mut Context<Self>) {
        let text = self.fitting(text);
        self.edited.set(text);
        self.changed_from_outside(window, cx);
    }

    /// Writes in place of a part of the text, as if it was pasted. It can be undone and tells nobody.
    pub fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.fitting(text);
        self.edited.put(Some(range), &text);
        self.changed_from_outside(window, cx);
    }

    /// Selects a part. The caret is at its end.
    pub fn select(&mut self, range: Range<usize>, window: &Window, cx: &mut Context<Self>) {
        self.edited.select(range.start, range.end);
        self.moved(window, cx);
        window.notify_text_selection_changed(&self.focus);
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    fn changed_from_outside(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.show(cx);
        self.moved(window, cx);
        window.notify_text_input_changed(&self.focus);
    }

    /// Line breaks as they are here, and none in a field with one line.
    fn fitting(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.kind.has_lines() {
            text
        } else {
            text.replace('\n', " ")
        }
    }

    /// What the user can write there, or in place of what is selected.
    fn with_room(&self, range: Option<&Range<usize>>, text: &str) -> String {
        let text = self.fitting(text);
        let Some(most) = self.most else {
            return text;
        };
        let units = |text: &str| text.encode_utf16().count();
        let gone = self.edited.meant(range.cloned());
        let own = self.edited.text();
        let mut room = most.saturating_sub(units(own) - units(&own[gone]));
        let fits = |letter: &char| {
            let fits = letter.len_utf16() <= room;
            room = room.saturating_sub(letter.len_utf16());
            fits
        };
        text.chars().take_while(fits).collect()
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        let text = self.edited.text();
        self.shown = if self.kind.is_hidden() {
            DOT.repeat(text.chars().count()).into()
        } else {
            text.to_owned().into()
        };
        cx.notify();
    }

    /// Where a place of the text is in what is drawn.
    fn shown_at(&self, at: usize) -> usize {
        if self.kind.is_hidden() {
            self.edited.text()[..at].chars().count() * DOT.len()
        } else {
            at
        }
    }

    fn range_shown(&self, range: &Range<usize>) -> Range<usize> {
        self.shown_at(range.start)..self.shown_at(range.end)
    }

    fn meant_by(&self, at: usize) -> usize {
        if !self.kind.is_hidden() {
            return at;
        }
        let text = self.edited.text();
        let mut letters = text.char_indices();
        letters.nth(at / DOT.len()).map_or(text.len(), |(at, _)| at)
    }

    /// Where the caret is in what is drawn.
    fn caret(&self) -> Spot {
        Spot {
            at: self.shown_at(self.edited.caret()),
            ends_row: self.ends_row,
        }
    }

    fn get_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selects_all_on_focus && self.drag.is_none() {
            self.edited.select(0, self.edited.text().len());
        }
        self.light_caret(window, cx);
        cx.emit(TextFieldEvent::Focused);
    }

    fn lose_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edited.finish_composing();
        self.drag = None;
        self.light_caret(window, cx);
        cx.emit(TextFieldEvent::Blurred);
    }

    /// Shows the caret, and lets it blink from now on.
    fn light_caret(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.is_caret_lit = self.focus.is_focused(window) && window.is_window_active();
        self._blink = self.is_caret_lit.then(|| {
            cx.spawn(async move |field, cx| {
                loop {
                    cx.background_executor().timer(BLINK).await;
                    let blinks = field.update(cx, |field, cx| {
                        field.is_caret_lit = !field.is_caret_lit;
                        cx.notify();
                    });
                    if blinks.is_err() {
                        break;
                    }
                }
            })
        });
        cx.notify();
    }

    /// The caret is somewhere else now.
    fn moved(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.ends_row = false;
        self.wanted_x = None;
        self.follows_caret = true;
        self.light_caret(window, cx);
        window.invalidate_character_coordinates();
    }

    /// The user changed the text.
    fn changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.show(cx);
        self.moved(window, cx);
        cx.emit(TextFieldEvent::Changed);
    }

    fn spot(&self, goal: Goal) -> Spot {
        let caret = self.caret();
        let shown = |at| Spot {
            at,
            ends_row: false,
        };
        let rows = match (goal, &self.rows) {
            // It would tell where the words of a secret are.
            (Goal::Beside(Step::Word, direction), _) if self.kind.is_hidden() => {
                return shown(self.shown_at(self.edited.beside(Step::All, direction)));
            }
            (Goal::Beside(step, direction), _) => {
                return shown(self.shown_at(self.edited.beside(step, direction)));
            }
            (_, None) => return caret,
            (_, Some(rows)) => rows,
        };
        let row = rows.row_of(caret);
        let x = self.wanted_x.unwrap_or_else(|| rows.place_of(caret).x);
        let page = (self.place.size.height / rows.row_height) as usize;
        let distance = match goal {
            Goal::RowEdge(direction) => return rows.edge(row, direction == Direction::Ahead),
            Goal::Page(_) => page.saturating_sub(1).max(1),
            _ => 1,
        };
        match goal {
            Goal::Row(Direction::Back) | Goal::Page(Direction::Back) => {
                match row.checked_sub(distance) {
                    Some(row) => rows.spot_in(row, x),
                    None => rows.edge(0, false),
                }
            }
            _ if row + distance < rows.count() => rows.spot_in(row + distance, x),
            _ => rows.edge(rows.count().saturating_sub(1), true),
        }
    }

    /// Moves the caret as a key says.
    fn go(&mut self, goal: Goal, extends: bool, window: &Window, cx: &mut Context<Self>) {
        let selected = self.edited.selected();
        let caret = self.caret();
        let mut spot = self.spot(goal);
        // Leaving a selection goes to its edge first.
        if let Goal::Beside(Step::Letter, direction) = goal
            && !extends
            && !selected.is_empty()
        {
            spot = Spot {
                at: self.shown_at(match direction {
                    Direction::Back => selected.start,
                    Direction::Ahead => selected.end,
                }),
                ends_row: false,
            };
        }
        let is_up_or_down = matches!(goal, Goal::Row(_) | Goal::Page(_));
        // Only a Mac goes on to the edge from the first and the last row.
        if let (Goal::Row(_), Some(rows)) = (goal, &self.rows)
            && Keyboard::of(cx) == Keyboard::Other
            && rows.row_of(spot) == rows.row_of(caret)
        {
            spot = caret;
        }
        let x = self
            .rows
            .as_ref()
            .filter(|_| is_up_or_down)
            .map(|rows| self.wanted_x.unwrap_or_else(|| rows.place_of(caret).x));
        self.move_to(spot, extends, window, cx);
        self.wanted_x = x;
        cx.emit(TextFieldEvent::Moved);
    }

    fn move_to(&mut self, spot: Spot, extends: bool, window: &Window, cx: &mut Context<Self>) {
        let at = self.meant_by(spot.at);
        if extends {
            self.edited.extend(at);
        } else {
            self.edited.go(at);
        }
        self.moved(window, cx);
        self.ends_row = spot.ends_row;
    }

    fn act(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            Act::Go(goal) => self.go(goal, false, window, cx),
            Act::Extend(goal) => self.go(goal, true, window, cx),
            Act::SelectAll => {
                self.edited.select(0, self.edited.text().len());
                self.light_caret(window, cx);
                cx.emit(TextFieldEvent::Moved);
            }
            Act::Copy => {
                self.copy(cx);
            }
            _ if self.is_disabled => {}
            Act::Return if !self.kind.has_lines() => cx.emit(TextFieldEvent::Return),
            Act::Return => {
                self.edited.type_text(None, "\n");
                self.changed(window, cx);
            }
            Act::Delete(goal) => {
                let to = self.meant_by(self.spot(goal).at);
                if self.edited.delete(to) {
                    self.changed(window, cx);
                }
            }
            Act::Cut => {
                if self.copy(cx) {
                    self.edited.put(None, "");
                    self.changed(window, cx);
                }
            }
            Act::Paste => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.paste(item, window, cx);
                }
            }
            Act::Undo => {
                if self.edited.undo() {
                    self.changed(window, cx);
                }
            }
            Act::Redo => {
                if self.edited.redo() {
                    self.changed(window, cx);
                }
            }
        }
    }

    /// False if there is nothing to copy or nobody may.
    fn copy(&self, cx: &App) -> bool {
        let selected = self.edited.selected();
        if selected.is_empty() || self.kind.is_hidden() {
            return false;
        }
        let text = self.edited.text()[selected].to_owned();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        true
    }

    fn hear_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(act) = act(&event.keystroke, Keyboard::of(cx)) else {
            return;
        };
        // A page may only look at the clipboard when the browser says that something is pasted.
        if act == Act::Paste && cfg!(target_family = "wasm") {
            return;
        }
        // A form may do something else with Return, and nothing else is left for it.
        cx.stop_propagation();
        // What an input method left unfinished stays as it is.
        self.edited.finish_composing();
        self.act(act, window, cx);
        window.notify_text_input_changed(&self.focus);
    }

    /// The closest that the text can be scrolled to.
    fn within(&self, wanted: Point<Pixels>, rows: &Rows) -> Point<Pixels> {
        let size = self.place.size;
        // The caret needs room after the last character.
        let most = point(
            (rows.width + CARET - size.width).max(px(0.)),
            (rows.height() - size.height).max(px(0.)),
        );
        let x = if self.kind.has_lines() {
            px(0.)
        } else if self.is_at_end && rows.width < size.width {
            // The room is in front of the text.
            rows.width - size.width
        } else {
            wanted.x.clamp(px(0.), most.x)
        };
        point(x, wanted.y.clamp(px(0.), most.y))
    }

    /// Takes over how the text is laid out in `place`.
    fn lay(&mut self, rows: Rows, place: Bounds<Pixels>) {
        self.place = place;
        let mut wanted = self.scrolled;
        if std::mem::take(&mut self.follows_caret) {
            let caret = rows.place_of(self.caret());
            let size = place.size;
            let far = point(caret.x + CARET, caret.y + rows.row_height);
            wanted.x = wanted.x.min(caret.x).max(far.x - size.width);
            wanted.y = wanted.y.min(caret.y).max(far.y - size.height);
        }
        self.scrolled = self.within(wanted, &rows);
        self.rows = Some(rows);
    }

    /// Where a part of the text is in the window.
    fn bounds_of(&self, range: &Range<usize>) -> Option<Bounds<Pixels>> {
        let rows = self.rows.as_ref()?;
        let origin = self.place.origin - self.scrolled;
        let covered = rows.covered(&self.range_shown(range));
        let first = covered.first().copied().unwrap_or_else(|| {
            let at = self.shown_at(range.start);
            let caret = Spot {
                at,
                ends_row: self.ends_row,
            };
            Bounds::new(rows.place_of(caret), gpui::size(CARET, rows.row_height))
        });
        Some(Bounds::new(origin + first.origin, first.size))
    }
}

/// What stands for a character of a secret. It is one unit of UTF-16, in which systems count.
const DOT: &str = "•";
/// The width of the caret.
const CARET: Pixels = px(1.);

impl Render for TextField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (field, on_key) = (cx.entity(), self.on_key.clone());
        let role = match self.kind {
            Kind::Lines { .. } | Kind::Page => Role::MultilineTextInput,
            Kind::Line => Role::TextInput,
            Kind::Secret { .. } => Role::PasswordInput,
        };
        div()
            .named(self.name.clone())
            .role(role)
            .aria_label(self.label.clone())
            // The dots of a secret, not what it says.
            .aria_value(self.shown.clone())
            .aria_placeholder(self.placeholder.clone())
            .key_context(TEXT_FIELD)
            .track_focus(&self.focus)
            // Some shortcuts of the app belong to the text here.
            .key_context("TextField")
            .w_full()
            .when(self.kind == Kind::Page, gpui::Styled::h_full)
            .cursor(CursorStyle::IBeam)
            .on_key_down(move |event, window, cx| {
                // The owner may change the field, so it is not in use yet.
                let is_composing = field.read(cx).is_composing();
                let takes = on_key.as_ref().filter(|_| !is_composing);
                if takes.is_some_and(|takes| takes(&event.keystroke, window, cx)) {
                    cx.stop_propagation();
                    return;
                }
                field.update(cx, |field, cx| field.hear_key(event, window, cx));
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press_mouse))
            .on_scroll(cx.listener(|field, event, window, cx| {
                field.scroll(event, window, cx);
            }))
            .child(Surface::new(cx.entity()))
    }
}
