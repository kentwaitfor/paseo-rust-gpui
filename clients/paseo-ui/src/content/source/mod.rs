//! The view of the text of a whole file, which can also be the editor.

mod coding;
mod colors;
mod editing;
mod finding;
mod input;
mod keys;
mod page;
mod ruler;
mod vim;

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, ClipboardItem, Context, EventEmitter, FocusHandle, KeyDownEvent, MouseDownEvent, Pixels,
    Point, ScrollEvent, SharedString, Size, Task, Window, WindowTextSystem, div, point, px,
};
use paseo_content::source::buffer::{Buffer, Selection, Step, Way};
use paseo_content::source::commands::Direction;
use paseo_content::source::going::Origin;
use paseo_content::source::{Document, Hit, Setting, Spaces, Spot, Text, Wrap};
use paseo_highlight::Syntax;
pub use paseo_vim::Mode as VimMode;
use paseo_vim::{Change, Update};

use super::code::{self, Pieces};
use super::face::{Face, Fonts};
use super::selection::{CONTEXT, Copy};
use super::style::{Choices, Density, Style};
use crate::names::{Name, Named};
use crate::scrollbar::Bar;
use crate::shell::{FocusNext, FocusPrevious};
use crate::theme::ActiveTheme;
use coding::Coding;
use editing::MARGIN;
use finding::Finding;
pub use finding::{Chosen, Covered};
use ruler::{Measure, fixed_width};

/// What an arrow key scrolls.
const STEP: f64 = 40.;

/// What a file looks like in Paseo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// The one that can be changed on a computer. It has numbers.
    Editor { wraps: bool },
    /// A larger one there.
    Plain,
    /// On a phone. It has numbers, and long lines go on below.
    Phone,
}

/// The number of a line, and how many letters come before the place in it, both from one on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Letter,
    Word,
    Line,
}

/// Selecting with the mouse.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Drag {
    unit: Unit,
    from: From,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum From {
    /// What was pressed on.
    Unit(Range<usize>),
    /// It goes on with what was selected before.
    Anchor(usize),
}

impl Drag {
    /// What is selected when the mouse is on this.
    fn selection(&self, on: &Range<usize>) -> Selection {
        let (anchor, head) = match &self.from {
            From::Unit(from) if on.start < from.start => (from.end, on.start),
            From::Unit(from) => (from.start, on.end.max(from.end)),
            From::Anchor(anchor) if on.start <= *anchor && *anchor <= on.end => (on.start, on.end),
            From::Anchor(anchor) => {
                let is_before = on.start.abs_diff(*anchor) > on.end.abs_diff(*anchor);
                (*anchor, if is_before { on.start } else { on.end })
            }
        };
        Selection { anchor, head }
    }
}

/// What a person did in an editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceEvent {
    /// The text is another one now.
    Edited,
    /// They want it to be saved at once.
    Saves,
    /// They want to look for something, but nobody said what.
    Finds,
    /// They are done with that.
    StopsFinding,
    /// They want to say which line to go to.
    AsksForLine,
}

/// What the page is scrolled to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Follows {
    Caret,
    Place(usize),
    /// All of it, if there is room.
    Selection,
}

type Clock = Box<dyn Fn(&App) -> Duration>;

struct Laid {
    document: Document,
    /// What measured it.
    system: Rc<WindowTextSystem>,
    scale: f32,
    font: (Face, SharedString),
    fixed: Option<f64>,
    /// What is beside the lines.
    gutter: f32,
    /// Where the letters are in a row, and how high they are.
    letters: (f32, f32),
}

/// Shows a text that can be selected, and also changed if the owner allows it. It fills its parent, and scrolls on its
/// own.
pub struct Source {
    name: Name,
    label: SharedString,
    buffer: Buffer,
    is_editable: bool,
    form: Form,
    choices: Choices,
    colors: Arc<[Pieces]>,
    /// The name of the file, if it is to be colored.
    colored_as: Option<String>,
    coloring: Option<Task<()>>,
    coding: Coding,
    focus: FocusHandle,
    scroll: f64,
    sideways: f64,
    /// The line to go to as soon as it is known where it is.
    wanted: Option<usize>,
    room: Size<Pixels>,
    laid: Option<Laid>,
    drag: Option<Drag>,
    /// The caret is at the end of a row, not at the start of the next one.
    ends_row: bool,
    /// Where the caret wants to be while it goes up and down through shorter rows.
    wanted_x: Option<f64>,
    /// Which side of its place it is on, if a key said so.
    side: Option<Direction>,
    /// It has moved and has to be seen.
    follows: Option<Follows>,
    finding: Finding,
    keys: vim::Keys,
    /// How high the row for commands is.
    below: Pixels,
    /// What was changed since the owner heard of it.
    steps: Vec<Step>,
    has_focus: bool,
    is_caret_lit: bool,
    blink: Option<Task<()>>,
    clock: Clock,
    /// Until then, Tab goes on to what is after the editor.
    leaves_until: Duration,
    /// It always does that.
    leaves_with_tab: bool,
    /// Where it was drawn.
    origin: Point<Pixels>,
    /// Where the scrollbar was taken, and how far the page was scrolled then.
    bar_held: Option<(Pixels, Pixels)>,
}

impl Source {
    pub fn new(
        name: Name,
        label: impl Into<SharedString>,
        text: &str,
        form: Form,
        choices: Choices,
        cx: &mut Context<Self>,
    ) -> Self {
        let opened = cx.background_executor().now();
        Self {
            name,
            label: label.into(),
            buffer: Buffer::new(Arc::new(Text::new(text.into()))),
            is_editable: false,
            form,
            choices,
            colors: Arc::new([]),
            colored_as: None,
            coloring: None,
            coding: Coding::default(),
            // On a phone nobody goes there with the keyboard.
            focus: cx.focus_handle().tab_stop(form != Form::Phone),
            scroll: 0.,
            sideways: 0.,
            wanted: None,
            room: Size::default(),
            laid: None,
            drag: None,
            ends_row: false,
            wanted_x: None,
            side: None,
            follows: None,
            finding: Finding::default(),
            keys: vim::Keys::default(),
            below: px(0.),
            steps: Vec::new(),
            has_focus: false,
            is_caret_lit: false,
            blink: None,
            clock: Box::new(move |cx| cx.background_executor().now() - opened),
            leaves_until: Duration::ZERO,
            leaves_with_tab: false,
            origin: Point::default(),
            bar_held: None,
        }
    }

    /// Lets a person change the text. All its lines have to end with a line feed then.
    #[must_use]
    pub fn editable(mut self) -> Self {
        self.is_editable = true;
        self.focus = self.focus.tab_stop(true);
        self
    }

    pub fn text(&self) -> &str {
        self.buffer.text().whole()
    }

    /// Finds the colors for a file with this name, while the text can already be seen, and again after each change.
    pub fn color_as(&mut self, path: &str, cx: &mut Context<Self>) {
        self.colored_as = Some(path.to_owned());
        self.color(cx);
    }

    fn color(&mut self, cx: &mut Context<Self>) {
        // Another one starts when the last one is done, so that fast typing does not start one for each letter.
        let Some(path) = self.colored_as.clone().filter(|_| self.coloring.is_none()) else {
            return;
        };
        let text = self.buffer.text().clone();
        let own = text.clone();
        let language = self.coding.is_slow().then(|| self.language());
        let work = cx.background_executor().spawn(async move {
            let whole = text.copied(0..text.whole().len());
            let syntax =
                language.and_then(|language| Syntax::read_unless(&whole, language, || false));
            (Arc::from(code::pieces(&whole, &path)), syntax)
        });
        self.coloring = Some(cx.spawn(async move |source, cx| {
            let (colors, syntax) = work.await;
            // It may be gone by then.
            let _ = source.update(cx, |source, cx| {
                source.coloring = None;
                if !Arc::ptr_eq(source.buffer.text(), &own) {
                    source.color(cx);
                    return;
                }
                source.colors = colors;
                if let Some(syntax) = syntax {
                    source.coding.keep(own, syntax);
                }
                cx.notify();
            });
        }));
    }

    /// Shows what the file says now, at the same place. Tells whether that is something else.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if self.text() == text {
            return false;
        }
        let head = self.buffer.selection().head;
        let change = Change {
            range: 0..self.text().len(),
            added: text.to_owned(),
        };
        let place = if self.is_editable {
            text.floor_char_boundary(head)
        } else {
            0
        };
        self.buffer = Buffer::new(Arc::new(Text::new(text.into()))).selecting(Selection::at(place));
        self.colors = Arc::new([]);
        self.coding = Coding::default();
        self.laid = None;
        self.drag = None;
        self.ends_row = false;
        self.wanted_x = None;
        self.finding.count(self.buffer.text());
        self.color(cx);
        let update = Update {
            changes: vec![change],
            selects: true,
        };
        self.tell_vim(update, cx);
        cx.notify();
        true
    }

    pub fn set_look(&mut self, form: Form, choices: Choices, cx: &mut Context<Self>) {
        if (self.form, &self.choices) != (form, &choices) {
            self.form = form;
            self.choices = choices;
            cx.notify();
        }
    }

    /// Goes to a line, whose number is from one on. If there are fewer, it goes to the last one.
    pub fn show_line(&mut self, number: usize, cx: &mut Context<Self>) {
        let text = self.buffer.text();
        let line = number.clamp(1, text.line_count()) - 1;
        let start = text.range(line).start;
        self.wanted = Some(line);
        self.buffer.select(Selection::at(start));
        self.ends_row = false;
        self.wanted_x = None;
        self.tell_vim_selected(cx);
        cx.notify();
    }

    /// What a line that somebody is asked for now is about.
    pub fn origin(&self) -> Origin {
        Origin::new(self.buffer.text().clone(), self.buffer.selection().head)
    }

    /// Goes to the line that somebody wrote, as [`Origin::place`] understands it.
    pub fn go_to(&mut self, origin: &Origin, written: &str, cx: &mut Context<Self>) {
        let text = self.buffer.text().clone();
        let Some(place) = origin.place(&text, written) else {
            return;
        };
        self.wanted = Some(text.line_at(place));
        self.select_by(Way::Search, Selection::at(place), cx);
        self.moved(false, cx);
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn cursor(&self) -> Cursor {
        let (text, place) = (self.buffer.text(), self.buffer.selection().head);
        let line = text.line_at(place);
        let range = text.range(line);
        let before = &text.whole()[range.start..place.min(range.end)];
        Cursor {
            line: line + 1,
            column: before.encode_utf16().count() + 1,
        }
    }

    /// What copying gives now.
    pub fn copied(&self) -> Option<String> {
        let copied = self.buffer.text();
        let copied = copied.copied(self.buffer.selection().range());
        Some(copied).filter(|text| !text.is_empty())
    }

    fn style(&self, cx: &App) -> Style {
        Style::new(cx.theme(), self.choices.clone(), Density::default())
    }

    /// Lays out what is in sight.
    fn settle(&mut self, room: Size<Pixels>, style: &Style, fonts: &Fonts) {
        self.room = room;
        let face = style.code_face();
        let font = (face, style.choices.mono.clone());
        let before = self.laid.take();
        let fixed = match &before {
            Some(laid) if laid.font == font => laid.fixed,
            _ => fixed_width(fonts, face),
        };
        let ruler = Measure { fonts, face, fixed };
        let gutter = self.gutter(&ruler);
        let setting = self.setting(face, f32::from(room.width) - gutter, fonts.scale);
        let mut document = match before {
            Some(laid) if laid.font == font && *laid.document.setting() == setting => laid.document,
            before => {
                let document = Document::new(self.buffer.text().clone(), setting, &ruler);
                if let Some(before) = before {
                    let anchor = before.document.anchor(self.scroll);
                    self.scroll = document.scroll_to(&anchor);
                }
                document
            }
        };
        let view = f64::from(room.height);
        let seen = self.sideways..self.sideways + f64::from(room.width);
        if let Some(line) = self.wanted.take() {
            let line = line.min(document.text().line_count() - 1);
            // Once it was measured what is around it.
            for _ in 0..2 {
                let middle = document.top(line) + setting.line_height / 2.;
                let most = (document.height() - view).max(0.);
                self.scroll = (middle - view / 2.).clamp(0., most);
                document.settle(&mut self.scroll, view, seen.clone(), &ruler);
            }
        }
        if let Some(what) = self.follows.take() {
            let room = gpui::size(room.width - px(gutter), room.height);
            self.follow(what, &mut document, room, &ruler);
        }
        let most = (document.height() - view).max(0.);
        self.scroll = self.scroll.clamp(0., most);
        let seen = self.sideways..self.sideways + f64::from(room.width);
        document.settle(&mut self.scroll, view, seen, &ruler);
        self.laid = Some(Laid {
            document,
            system: fonts.system.clone(),
            scale: fonts.scale,
            font,
            fixed,
            gutter,
            letters: fonts.letters(face, setting.line_height as f32),
        });
        self.keep_in_page();
    }

    /// Scrolls no further than it needs.
    fn follow(
        &mut self,
        what: Follows,
        document: &mut Document,
        room: Size<Pixels>,
        ruler: &Measure,
    ) {
        let caret = self.spot();
        let [other, caret] = match what {
            Follows::Caret => [caret; 2],
            Follows::Place(place) if place != caret.place => [Spot::at(place); 2],
            Follows::Place(_) => [caret; 2],
            Follows::Selection => [Spot::at(self.buffer.selection().anchor), caret],
        };
        let (view, width) = (f64::from(room.height), f64::from(room.width));
        let row = document.setting().line_height as f32;
        let (above, high) = ruler.fonts.letters(ruler.face, row);
        let near = |scroll: &mut f64, seen: Range<f64>, from: f64, to: f64| {
            if from < *scroll + seen.start + MARGIN {
                *scroll = from - seen.start - MARGIN;
            } else if to > *scroll + seen.end - MARGIN {
                *scroll = to - seen.end + MARGIN;
            }
        };
        let Covered { top, bottom } = self.finding.covered;
        // Once what is around it was measured, it is known where it is.
        for _ in 0..2 {
            document.measure_at(other.place, ruler);
            document.measure_at(caret.place, ruler);
            let ends = [document.position(other), document.position(caret)];
            let from = ends[0].1.min(ends[1].1) + f64::from(above);
            let to = ends[0].1.max(ends[1].1) + f64::from(above + high);
            near(&mut self.scroll, top..view - bottom, from, to);
            let most = (document.height() - view).max(0.);
            self.scroll = self.scroll.clamp(0., most);
            if document.setting().wrap.is_none() {
                let ends = ends.map(|(x, _)| x + f64::from(self.indent()));
                let (from, to) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
                near(&mut self.sideways, 0. ..width, from, to);
                self.sideways = self.sideways.max(0.);
            }
            let seen = self.sideways..self.sideways + width;
            document.settle(&mut self.scroll, view, seen, ruler);
        }
    }

    fn setting(&self, face: Face, room: f32, scale: f32) -> Setting {
        // A browser keeps lengths in parts of a pixel of the screen.
        let part = 1. / (64. * f64::from(scale));
        let line_height = (f64::from(face.size) * 1.45 / part).floor() * part;
        let wrap = |room: f32, spaces| {
            Some(Wrap {
                room: room.max(0.).into(),
                spaces,
            })
        };
        let (around, wrap) = match self.form {
            Form::Editor { wraps: true } => (16., wrap(room - BEFORE - AFTER, Spaces::Stay)),
            Form::Editor { wraps: false } | Form::Plain => (16., None),
            Form::Phone => (0., wrap(room, Spaces::Hang)),
        };
        Setting {
            line_height,
            around,
            wrap,
        }
    }

    fn gutter(&self, ruler: &Measure) -> f32 {
        use paseo_content::diff::Ruler;
        match self.form {
            Form::Editor { .. } => {
                let highest = "9".repeat(self.buffer.text().line_count().to_string().len());
                (ruler.width(&highest) as f32 + 8.).max(20.) + 1.
            }
            Form::Plain => 0.,
            Form::Phone => 56.,
        }
    }

    /// From the edge of the lines to their text.
    fn indent(&self) -> f32 {
        match self.form {
            Form::Editor { .. } | Form::Plain => BEFORE,
            Form::Phone => 0.,
        }
    }

    fn view(&self) -> f64 {
        self.room.height.into()
    }

    /// How far the page can be scrolled.
    fn most(&self) -> f64 {
        let height = self.laid.as_ref().map_or(0., |laid| laid.document.height());
        (height - self.view()).max(0.)
    }

    /// How far its lines can be.
    fn most_sideways(&self) -> f64 {
        let Some(laid) = &self.laid else { return 0. };
        if laid.document.setting().wrap.is_some() {
            return 0.;
        }
        let room = f32::from(self.room.width) - laid.gutter - BEFORE - AFTER;
        (laid.document.width() - f64::from(room)).max(0.)
    }

    fn keep_in_page(&mut self) {
        self.scroll = self.scroll.clamp(0., self.most());
        self.sideways = self.sideways.clamp(0., self.most_sideways());
    }

    fn scroll_to(&mut self, scroll: f64, sideways: f64, cx: &mut Context<Self>) -> bool {
        let before = (self.scroll, self.sideways);
        (self.scroll, self.sideways) = (scroll, sideways);
        self.keep_in_page();
        let has_moved = before != (self.scroll, self.sideways);
        if has_moved {
            cx.notify();
        }
        has_moved
    }

    /// Tells whether anything was scrolled.
    fn wheel(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) -> bool {
        let mut delta = event.delta.pixel_delta(window.line_height());
        if event.modifiers.shift && delta.x == px(0.) {
            delta = point(delta.y, px(0.));
        }
        // It goes along one of both ways.
        if delta.x.abs() <= delta.y.abs() {
            delta.x = px(0.);
        } else {
            delta.y = px(0.);
        }
        let (x, y) = (f64::from(delta.x), f64::from(delta.y));
        self.scroll_to(self.scroll - y, self.sideways - x, cx)
    }

    fn bar(&self) -> Option<Bar> {
        let (most, scroll) = (px(self.most() as f32), px(self.scroll as f32));
        Bar::new(self.room.height, most, scroll)
    }

    fn hit(&self, at: Point<Pixels>) -> Option<Hit> {
        let laid = self.laid.as_ref()?;
        let x = f64::from(f32::from(at.x) - laid.gutter - self.indent()) + self.sideways;
        Some(laid.document.hit(x, f64::from(at.y) + self.scroll))
    }

    /// The letters, the word or the line at a place in the view.
    fn unit_at(&self, at: Point<Pixels>, unit: Unit) -> Option<(Range<usize>, Spot)> {
        let hit = self.hit(at)?;
        let document = &self.laid.as_ref()?.document;
        let range = match unit {
            Unit::Letter => hit.spot.place..hit.spot.place,
            Unit::Word => document.word(hit.letter),
            Unit::Line => document.line(hit.letter),
        };
        Some((range, hit.spot))
    }

    fn press(
        &mut self,
        event: &MouseDownEvent,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let unit = match event.click_count {
            0 | 1 => Unit::Letter,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        let Some((on, spot)) = self.unit_at(at, unit) else {
            return;
        };
        let from = if event.modifiers.shift && unit == Unit::Letter {
            From::Anchor(self.buffer.selection().anchor)
        } else {
            From::Unit(on.clone())
        };
        self.drag = Some(Drag { unit, from });
        self.drag_to(&on, spot, cx);
        if self.is_editable {
            window.request_virtual_keyboard();
            window.notify_text_selection_changed(&self.focus);
        }
    }

    fn drag_to(&mut self, on: &Range<usize>, spot: Spot, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else { return };
        let selection = drag.selection(on);
        let ends_row = drag.unit == Unit::Letter && spot.ends_row;
        let has_moved = self.buffer.selection() != selection;
        if has_moved {
            self.select_by(Way::Mouse, selection, cx);
        }
        self.ends_row = ends_row;
        self.wanted_x = None;
        self.side = None;
        if has_moved {
            self.tell_vim_selected(cx);
        }
        self.light(cx);
    }

    fn drag_mouse(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        // It goes on where the mouse went out.
        let beyond = |at: Pixels, room: Pixels| f64::from(at.min(px(0.)) + (at - room).max(px(0.)));
        let gutter = px(self.laid.as_ref().map_or(0., |laid| laid.gutter));
        let (x, y) = (
            beyond(at.x - gutter, self.room.width - gutter),
            beyond(at.y, self.room.height),
        );
        self.scroll_to(self.scroll + y, self.sideways + x, cx);
        let Some(unit) = self.drag.as_ref().map(|drag| drag.unit) else {
            return;
        };
        if let Some((on, spot)) = self.unit_at(at, unit) {
            self.drag_to(&on, spot, cx);
        }
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        let all = Selection {
            anchor: 0,
            head: self.text().len(),
        };
        self.select_by(Way::Keys, all, cx);
        self.tell_vim_selected(cx);
        cx.notify();
    }

    fn press_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_editable {
            self.hear_key(event, window, cx);
            return;
        }
        let keystroke = &event.keystroke;
        if self.form == Form::Plain && self.look_with(keystroke, cx) {
            return cx.stop_propagation();
        }
        let command = keystroke.modifiers.platform || keystroke.modifiers.control;
        let page = self.view() * 0.875;
        let to = match keystroke.key.as_str() {
            "a" | "A" if command => {
                self.select_all(cx);
                cx.stop_propagation();
                return;
            }
            _ if keystroke.modifiers.modified() => return,
            "up" => self.scroll - STEP,
            "down" => self.scroll + STEP,
            "pageup" => self.scroll - page,
            "pagedown" => self.scroll + page,
            "home" => 0.,
            "end" => self.most(),
            _ => return,
        };
        self.scroll_to(to, self.sideways, cx);
        cx.stop_propagation();
    }
}

/// Around the text of each line.
const BEFORE: f32 = 6.;
const AFTER: f32 = 2.;

impl EventEmitter<SourceEvent> for Source {}

impl Render for Source {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.style(cx);
        let has_focus = self.focus.is_focused(window) && window.is_window_active();
        if self.has_focus != has_focus {
            self.has_focus = has_focus;
            self.light(cx);
        }
        let role = if self.is_editable {
            gpui::Role::MultilineTextInput
        } else {
            gpui::Role::Document
        };
        let tab = |direction| {
            move |source: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                if !source.tab(direction, window, cx) {
                    cx.propagate();
                }
            }
        };
        let (more, less) = (tab(Direction::Ahead), tab(Direction::Back));
        let row = self.vim_row(window, cx);
        let text = div()
            .named(self.name.clone())
            .role(role)
            .aria_label(self.label.clone())
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(cx.listener(|source, _: &Copy, window, cx| {
                if source.is_editable {
                    source.hear_copy(window, cx);
                } else if let Some(text) = source.copied() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }))
            .on_action(cx.listener(move |source, _: &FocusNext, window, cx| {
                more(source, window, cx);
            }))
            .on_action(cx.listener(move |source, _: &FocusPrevious, window, cx| {
                less(source, window, cx);
            }))
            .on_key_down(cx.listener(Self::press_key))
            .child(page::Page::new(cx.entity(), style));
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(cx.theme().colors.surface0)
            .child(text)
            .children(row)
    }
}

#[cfg(feature = "driver")]
impl Source {
    /// The number of the line at the top, and how far the lines are scrolled sideways.
    pub fn at_top(&self) -> (usize, f64) {
        let line = self.laid.as_ref().map_or(0, |laid| {
            let seen = laid.document.lines_in(paseo_content::diff::Stretch {
                top: self.scroll,
                height: 1.,
            });
            seen.start
        });
        (line + 1, self.sideways)
    }
}
