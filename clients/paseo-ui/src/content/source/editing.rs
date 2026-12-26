//! What happens in an editor: the caret goes somewhere, or the text changes.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, ClipboardItem, Context, KeyDownEvent, Keystroke, Pixels, Window, px};
use paseo_content::source::buffer::{Edit, Selection, Way};
use paseo_content::source::commands::{self, Direction};
use paseo_content::source::{Spot, Text, comments};
use paseo_highlight::Break;
use paseo_vim::{KeyPress, Update};

use super::super::face::Fonts;
use super::keys::{Command, Erased, Goal, command};
use super::ruler::Measure;
use super::{Follows, Laid, Source, SourceEvent, colors};
use crate::shortcut::Keyboard;

use Direction::{Ahead, Back};

/// How long the caret can be seen, and then can't.
const BLINK: Duration = Duration::from_millis(600);
/// After Escape, Tab leaves the editor for so long.
const LEAVING: Duration = Duration::from_secs(2);
/// How close the caret may get to the edge of the page.
pub(super) const MARGIN: f64 = 5.;

/// What was copied without being selected.
#[derive(Default)]
struct CopiedLine(Option<String>);

impl gpui::Global for CopiedLine {}

impl Source {
    pub(super) fn spot(&self) -> Spot {
        Spot {
            place: self.buffer.selection().head,
            ends_row: self.ends_row,
        }
    }

    /// Lends out what measures the text, once it was laid out.
    pub(super) fn measuring<T>(
        &mut self,
        cx: &App,
        work: impl FnOnce(&mut Self, &mut Laid, &Measure) -> T,
    ) -> Option<T> {
        let style = self.style(cx);
        let mut laid = self.laid.take()?;
        let fonts = Fonts {
            system: &laid.system.clone(),
            ui: &style.choices.ui,
            mono: &style.choices.mono,
            scale: laid.scale,
        };
        let ruler = Measure {
            fonts: &fonts,
            face: laid.font.0,
            fixed: laid.fixed,
        };
        let result = work(self, &mut laid, &ruler);
        self.laid = Some(laid);
        Some(result)
    }

    pub(super) fn hear_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "escape" {
            self.leaves_until = Duration::ZERO;
        }
        let press = self.vim_press(&event.keystroke);
        if let Some(press) = &press
            && self.press_vim(press, window, cx)
        {
            window.notify_text_input_changed(&self.focus);
            return cx.stop_propagation();
        }
        self.do_key(&event.keystroke, window, cx);
        if let Some(press) = press {
            self.end_press(&press, window, cx);
        }
    }

    /// Copying is an action of the window, so its key is not heard.
    pub(super) fn hear_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_mac = Keyboard::of(cx) == Keyboard::Mac;
        let press = KeyPress {
            ctrl: !is_mac,
            meta: is_mac,
            ..KeyPress::new("c")
        };
        if !self.press_vim(&press, window, cx) {
            self.copy(cx);
            self.end_press(&press, window, cx);
        }
    }

    fn do_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = command(key, Keyboard::of(cx)) else {
            return;
        };
        // A page may only look at the clipboard when the browser says that something is pasted.
        if command == Command::Paste && cfg!(target_family = "wasm") {
            return;
        }
        if command == Command::Collapse {
            self.leaves_until = (self.clock)(cx) + LEAVING;
            if self.finding.is_open() {
                cx.stop_propagation();
                return cx.emit(SourceEvent::StopsFinding);
            }
            if self.buffer.selection().is_empty() {
                return;
            }
        }
        cx.stop_propagation();
        self.buffer.finish_composing();
        self.act(command, cx);
        window.notify_text_input_changed(&self.focus);
    }

    /// Tab indents, except after Escape. Tells whether it did.
    pub(super) fn tab(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let leaves = self.leaves_with_tab || (self.clock)(cx) < self.leaves_until;
        if !self.is_editable || leaves {
            return false;
        }
        let press = KeyPress {
            shift: direction == Back,
            ..KeyPress::new("Tab")
        };
        if self.press_vim(&press, window, cx) {
            return true;
        }
        self.act(Command::Indent(direction), cx);
        true
    }

    pub(super) fn act(&mut self, command: Command, cx: &mut Context<Self>) {
        let (text, selection) = (self.buffer.text().clone(), self.buffer.selection());
        let edit = match command {
            Command::Go(goal) => return self.go(goal, false, cx),
            Command::Extend(goal) => return self.go(goal, true, cx),
            Command::CrossBrackets => {
                let to = self
                    .syntax(cx)
                    .and_then(|syntax| syntax.across_brackets(selection.head));
                if let Some(to) = to {
                    self.select(Selection::at(to), false, cx);
                }
                return;
            }
            Command::GoToOtherLine(direction) => return self.go_to_other_line(direction, cx),
            Command::Delete(erased) => {
                let to = self.erased(erased, cx);
                commands::delete(selection, to)
            }
            Command::BreakLine => {
                let broken = self.break_line(selection, cx);
                Some(commands::break_line(&text, selection, broken))
            }
            Command::AddLine => {
                let place = commands::below(&text, selection);
                let indent = self.line_indent(place, Break::One, cx);
                Some(commands::add_line(&text, selection, indent))
            }
            Command::SplitLine => Some(commands::split_line(selection)),
            Command::SwapLetters => commands::swap_letters(&text, selection),
            Command::Indent(Ahead) => commands::indent_more(&text, selection),
            Command::Indent(Back) => commands::indent_less(&text, selection),
            Command::IndentAnew => {
                let indent = |place| self.line_indent(place, Break::None, cx);
                commands::indent_lines(&text, selection, indent)
            }
            Command::MoveLines(to) => commands::move_lines(&text, selection, to),
            Command::CopyLines(stays) => Some(commands::copy_lines(&text, selection, stays)),
            Command::DeleteLines => {
                let below = self.beside_row(self.spot(), self.wanted_x, Ahead, cx);
                let below = below.0.place;
                commands::delete_lines(&text, selection, below)
            }
            Command::CommentLines => {
                let at = self.comments(selection, cx);
                comments::toggle_lines(&text, selection, at)
            }
            Command::CommentBlock => {
                let at = self.comments(selection, cx);
                comments::toggle_block(&text, selection, at)
            }
            Command::SelectLine => {
                return self.select(commands::select_line(&text, selection), false, cx);
            }
            Command::SelectAround => {
                let part = self
                    .syntax(cx)
                    .and_then(|syntax| syntax.around(selection.range()));
                if let Some(part) = part {
                    let selection = Selection {
                        anchor: part.end,
                        head: part.start,
                    };
                    self.select(selection, false, cx);
                }
                return;
            }
            Command::SelectWord if selection.is_empty() => {
                self.buffer.select(commands::word(&text, selection.head));
                return self.moved(false, cx);
            }
            Command::SelectWord => {
                // Only one part can be selected, so in the original this one stays.
                if let Some(next) = commands::next_like(&text, selection) {
                    self.follows = Some(Follows::Place(next.end));
                    cx.notify();
                }
                return;
            }
            Command::SelectAll => {
                // It stays where it is, as in the original.
                let all = Selection {
                    anchor: 0,
                    head: text.whole().len(),
                };
                self.select_by(Way::Keys, all, cx);
                self.tell_vim_selected(cx);
                return self.light(cx);
            }
            Command::Collapse => {
                return self.select(Selection::at(selection.head), self.ends_row, cx);
            }
            Command::Copy => return self.copy(cx),
            Command::Cut => {
                let copied = commands::copied(&text, selection);
                self.copy(cx);
                Some(commands::cut(selection, &copied))
            }
            Command::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.paste_text(&text, cx);
                }
                return;
            }
            Command::Undo => {
                self.buffer.undo();
                return self.changed(cx);
            }
            Command::Redo => {
                self.buffer.redo();
                return self.changed(cx);
            }
            Command::UndoSelection => {
                let was_done = self.buffer.undo_selection();
                return self.went_back(was_done, &text, cx);
            }
            Command::RedoSelection => {
                let was_done = self.buffer.redo_selection();
                return self.went_back(was_done, &text, cx);
            }
            Command::Save => return cx.emit(SourceEvent::Saves),
            Command::Find(Ahead) => return self.find_next(cx),
            Command::Find(Back) => return self.find_previous(cx),
            Command::GoToLine => return cx.emit(SourceEvent::AsksForLine),
            Command::SwitchTab => {
                self.leaves_with_tab = !self.leaves_with_tab;
                return;
            }
        };
        let Some(edit) = edit else { return };
        let has_changes = !edit.changes.is_empty();
        self.edit(edit, cx);
        if let Command::Delete(Erased::Letter(direction)) = command
            && has_changes
        {
            self.side = Some(direction);
        }
    }

    pub(super) fn copy(&self, cx: &mut App) {
        let copied = commands::copied(self.buffer.text(), self.buffer.selection());
        if copied.text.is_empty() && !copied.is_line {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(copied.text.clone()));
        cx.set_global(CopiedLine(copied.is_line.then_some(copied.text)));
    }

    pub(super) fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.paste_beside_vim(cx);
        let text = plain(text);
        let line = cx.try_global::<CopiedLine>();
        let is_line = line.is_some_and(|line| line.0.as_ref() == Some(&text));
        let edit = commands::paste(self.buffer.text(), self.buffer.selection(), &text, is_line);
        self.edit(edit, cx);
    }

    pub(super) fn edit(&mut self, edit: Edit, cx: &mut Context<Self>) {
        let now = (self.clock)(cx);
        self.buffer.edit(edit, now);
        self.changed(cx);
    }

    /// The person changed the text.
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        let changes = self.follow_steps();
        self.settle_caret(false, cx);
        let update = Update {
            changes,
            selects: true,
        };
        self.tell_vim(update, cx);
        self.announce(cx);
    }

    /// Lets the owner know that the text is another one, unless a key is not done yet.
    pub(super) fn announce(&mut self, cx: &mut Context<Self>) {
        if self.steps.is_empty() || self.keys.is_busy() {
            return;
        }
        let mut own = self.colors.to_vec();
        for step in self.steps.drain(..) {
            colors::follow(&mut own, &step);
        }
        self.colors = own.into();
        self.finding.count(self.buffer.text());
        self.color(cx);
        cx.emit(SourceEvent::Edited);
    }

    pub(super) fn select_by(&mut self, way: Way, selection: Selection, cx: &App) {
        let now = (self.clock)(cx);
        self.buffer.select_by(way, selection, now);
    }

    /// The caret is somewhere else now.
    pub(super) fn moved(&mut self, ends_row: bool, cx: &mut Context<Self>) {
        self.settle_caret(ends_row, cx);
        self.tell_vim_selected(cx);
    }

    fn went_back(&mut self, was_done: bool, before: &Arc<Text>, cx: &mut Context<Self>) {
        if !was_done {
            return;
        }
        if Arc::ptr_eq(self.buffer.text(), before) {
            self.moved(false, cx);
        } else {
            self.changed(cx);
        }
    }

    fn select(&mut self, selection: Selection, ends_row: bool, cx: &mut Context<Self>) {
        self.select_by(Way::Keys, selection, cx);
        self.moved(ends_row, cx);
    }

    fn settle_caret(&mut self, ends_row: bool, cx: &mut Context<Self>) {
        self.ends_row = ends_row;
        self.wanted_x = None;
        self.side = None;
        self.follows = Some(Follows::Caret);
        self.light(cx);
    }

    /// Shows the caret, and lets it blink from now on.
    pub(super) fn light(&mut self, cx: &mut Context<Self>) {
        self.is_caret_lit = true;
        self.blink = (self.is_editable && self.has_focus).then(|| {
            cx.spawn(async move |source, cx| {
                loop {
                    cx.background_executor().timer(BLINK).await;
                    let blinks = source.update(cx, |source, cx| {
                        source.is_caret_lit = !source.is_caret_lit;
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

    fn go(&mut self, goal: Goal, extends: bool, cx: &mut Context<Self>) {
        let selection = self.buffer.selection();
        // Without Shift, keys that go only a little stop at the edge of what is selected.
        let edge = match goal {
            Goal::Letter(to) | Goal::Word(to) | Goal::Row(to) | Goal::Page(to) => Some(to),
            Goal::Part(_) | Goal::RowEdge(_) | Goal::LineEdge(_) | Goal::All(_) => None,
        };
        if let Some(direction) = edge.filter(|_| !extends && !selection.is_empty()) {
            let range = selection.range();
            let to = match direction {
                Back => range.start,
                Ahead => range.end,
            };
            return self.select(Selection::at(to), false, cx);
        }
        let (spot, x) = match goal {
            Goal::Row(direction) => self.beside_row(self.spot(), self.wanted_x, direction, cx),
            Goal::Page(direction) => self.beside_page(direction, cx),
            _ => (self.beside(goal, cx), None),
        };
        let anchor = if extends {
            selection.anchor
        } else {
            spot.place
        };
        let head = spot.place;
        let to = Selection { anchor, head };
        // It is on the side of the letter that it went over.
        let side = goal.direction().other();
        let is_sideways = matches!(goal, Goal::Letter(_) | Goal::Word(_));
        let stays = to == selection
            && spot.ends_row == self.ends_row
            && (is_sideways || self.side == Some(side));
        if stays {
            // Nobody hears of a key that does nothing.
            self.settle_caret(spot.ends_row, cx);
        } else {
            self.select(to, spot.ends_row, cx);
        }
        self.wanted_x = x;
        self.side = Some(side);
    }

    fn beside(&mut self, goal: Goal, cx: &App) -> Spot {
        let (text, spot) = (self.buffer.text().clone(), self.spot());
        let at = spot.place;
        let line = text.line_at(at);
        Spot::at(match goal {
            Goal::Letter(direction) => commands::beside_letter(&text, at, direction),
            Goal::Word(direction) => commands::beside_word(&text, at, direction),
            Goal::Part(direction) => {
                let is_ahead = direction == Ahead;
                let to = self
                    .syntax(cx)
                    .map(|syntax| syntax.beyond_part(at, is_ahead));
                return Spot {
                    place: to.unwrap_or(at),
                    ends_row: is_ahead,
                };
            }
            Goal::LineEdge(Back) => text.range(line).start,
            Goal::LineEdge(Ahead) => text.range(line).end,
            Goal::All(Back) => 0,
            Goal::All(Ahead) => text.whole().len(),
            Goal::RowEdge(direction) => {
                let row = self.row(cx);
                let line_range = text.range(line);
                return match direction {
                    Ahead if at == row.end => Spot::at(line_range.end),
                    Ahead => Spot {
                        place: row.end,
                        ends_row: row.end < line_range.end,
                    },
                    // A second press goes on to the start of the line.
                    Back if row.start == line_range.start || at == row.start => {
                        Spot::at(commands::line_start(&text, line, at))
                    }
                    Back => Spot::at(row.start),
                };
            }
            Goal::Row(_) | Goal::Page(_) => at,
        })
    }

    /// What is in the row of the caret.
    fn row(&mut self, cx: &App) -> std::ops::Range<usize> {
        let spot = self.spot();
        let row = self.measuring(cx, |_, laid, ruler| {
            laid.document.measure_at(spot.place, ruler);
            laid.document.row(spot)
        });
        row.unwrap_or(spot.place..spot.place)
    }

    /// The spot in the row above or below, and how far from the left the caret wants to be.
    fn beside_row(
        &mut self,
        spot: Spot,
        wanted_x: Option<f64>,
        direction: Direction,
        cx: &App,
    ) -> (Spot, Option<f64>) {
        let moved = self.measuring(cx, |_, laid, ruler| {
            let document = &mut laid.document;
            document.measure_at(spot.place, ruler);
            let (x, top) = document.position(spot);
            let (x, height) = (wanted_x.unwrap_or(x), document.setting().line_height);
            let middle = top + height / 2.;
            let y = match direction {
                Back => middle - height,
                Ahead => middle + height,
            };
            let row = document.row(spot);
            let around = document.setting().around;
            // There is no other row, so it goes to the end of this one.
            let to = if y < around {
                Spot::at(row.start)
            } else if y > document.height() - around {
                Spot::at(row.end)
            } else {
                document.reach(x, y, middle, ruler)
            };
            (to, Some(x))
        });
        moved.unwrap_or((spot, None))
    }

    /// The original adds a caret there. It only allows one, so the new one is the one that stays.
    fn go_to_other_line(&mut self, direction: Direction, cx: &mut Context<Self>) {
        let text = self.buffer.text().clone();
        let mut at = (self.spot(), self.wanted_x);
        let own = text.line_at(at.0.place);
        let last = match direction {
            Back => 0,
            Ahead => text.line_count() - 1,
        };
        if own == last {
            return;
        }
        while text.line_at(at.0.place) == own {
            let next = self.beside_row(at.0, at.1, direction, cx);
            if next.0.place == at.0.place {
                return;
            }
            at = next;
        }
        self.select(Selection::at(at.0.place), at.0.ends_row, cx);
        self.wanted_x = at.1;
        self.side = Some(direction.other());
    }

    fn beside_page(&mut self, direction: Direction, cx: &App) -> (Spot, Option<f64>) {
        let (spot, view) = (self.spot(), self.view());
        let moved = self.measuring(cx, |source, laid, ruler| {
            let document = &mut laid.document;
            document.measure_at(spot.place, ruler);
            let (x, top) = document.position(spot);
            let (x, height) = (source.wanted_x.unwrap_or(x), document.setting().line_height);
            let page = (view - MARGIN).max(height);
            let from = match direction {
                Back => top,
                Ahead => top + height,
            };
            let around = document.setting().around;
            let y = match direction {
                Back => (from - page).max(around),
                Ahead => (from + page).min(document.height() - around - 1.),
            };
            let to = document.reach(x, y, from, ruler);
            document.measure_at(to.place, ruler);
            // The caret stays where it is in the window, if it was in there.
            if top > source.scroll && top + height < source.scroll + view {
                source.scroll += document.position(to).1 - document.position(spot).1;
            }
            (to, Some(x))
        });
        moved.unwrap_or((spot, None))
    }

    fn erased(&mut self, erased: Erased, cx: &App) -> usize {
        let text = self.buffer.text().clone();
        let at = self.buffer.selection().head;
        // At an edge it takes the break of the line.
        let or_break = |edge: usize, direction| match direction {
            Back if at > edge => edge,
            Back => at.saturating_sub(1),
            Ahead if at < edge => edge,
            Ahead => text.whole().len().min(at + 1),
        };
        match erased {
            Erased::Letter(Back) => commands::backspace(&text, at),
            Erased::Letter(Ahead) => commands::beside_letter(&text, at, Ahead),
            Erased::Word(direction) => commands::word_to_delete(&text, at, direction),
            Erased::RestOfLine => commands::rest_to_delete(&text, at),
            Erased::RowEdge(direction) => {
                let row = self.row(cx);
                or_break(
                    if direction == Back {
                        row.start
                    } else {
                        row.end
                    },
                    direction,
                )
            }
        }
    }

    /// Where a caret is drawn in the view, if it is on the page.
    pub(super) fn caret_at(&self, spot: Spot) -> Option<(Pixels, Pixels)> {
        let laid = self.laid.as_ref()?;
        let (x, y) = laid.document.position(spot);
        let left = laid.gutter + self.indent() + (x - self.sideways) as f32;
        Some((px(left), px((y - self.scroll) as f32)))
    }
}

/// All lines of an editor end in the same way.
pub(super) fn plain(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
