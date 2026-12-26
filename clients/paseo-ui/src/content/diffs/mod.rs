//! The view of the changes of whole files.

mod header;
mod measure;
mod notes;
mod page;
mod paint;

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    ClipboardItem, Context, EventEmitter, FocusHandle, KeyDownEvent, MouseDownEvent, Pixels, Point,
    ScrollEvent, Size, Task, Window, div, point, px,
};
use paseo_content::diff::{
    Arrangement, Document, File, Hit, Position, Rooms, Selection, Setting, Spot, Stretch, window_at,
};

use super::face::{Face, Fonts};
use super::selection::{CONTEXT, Copy};
use super::style::{Choices, Density, Style};
use crate::file_drag::FileSource;
use crate::names::{self, Named};
use crate::pointer::Pointer;
use crate::scrollbar::Bar;
use crate::theme::ActiveTheme;
use measure::{Measure, Widths};
use notes::Adding;
pub use notes::{DrawNote, Notes};
use paint::Look;

/// How long a new size has to last before lines are broken for it.
const SETTLED: Duration = Duration::from_millis(120);
/// A press that moves less is a click.
const DRAGGED: f64 = 4.;

/// Something that a page can't do on its own.
#[derive(Debug, Clone, PartialEq)]
pub enum DiffsEvent {
    /// The header of a file was pressed, which also opened or closed it.
    Pressed {
        path: String,
    },
    /// The right button went down on a header, or on a line.
    HeaderMenu {
        path: String,
        at: Point<Pixels>,
    },
    TextMenu {
        at: Point<Pixels>,
    },
    /// Somebody wants to write about this line.
    Commented(Spot),
}

/// Shows changed files below each other. It fills its parent, and scrolls on its own.
pub struct Diffs {
    files: Vec<Arc<File>>,
    collapsed: HashSet<String>,
    arrangement: Arrangement,
    wraps: bool,
    /// Whether files can be opened and closed.
    folds: bool,
    choices: Choices,
    /// Space below the last file.
    inset: f64,
    focus: FocusHandle,
    scroll: f64,
    sideways: HashMap<String, f64>,
    /// The file to go to as soon as it is there.
    wanted: Option<String>,
    laid: Option<Laid>,
    is_changed: bool,
    room: Room,
    selection: Option<Selection>,
    drag: Option<Drag>,
    /// The file whose header the mouse is on.
    active: Option<String>,
    /// The file that was pressed last. Nobody sees that, but it is told.
    selected: Option<String>,
    /// Where the scrollbar was taken, and how far the page was scrolled then.
    held: Option<(Pixels, Pixels)>,
    /// The line that the menu was opened on.
    menu: Option<Position>,
    notes: Option<Notes>,
    adding: Option<Adding>,
    /// Files can be dragged from their headers.
    source: Option<FileSource>,
}

struct Laid {
    document: Document,
    widths: Widths,
    font: (Face, gpui::SharedString),
    /// What was measured for the place that the page is scrolled to.
    window: Stretch,
}

/// The size that lines are broken for. It follows the window once that rests.
#[derive(Default)]
struct Room {
    used: Size<Pixels>,
    latest: Size<Pixels>,
    is_pressed: bool,
    settling: Option<Task<()>>,
}

struct Drag {
    from: Point<Pixels>,
    has_moved: bool,
    /// It took away an earlier selection, and does nothing else if it is a click.
    dismisses: bool,
    unit: Unit,
    anchor: Range<Position>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Letter,
    Word,
    Line,
}

impl EventEmitter<DiffsEvent> for Diffs {}

impl Diffs {
    pub fn new(files: Vec<Arc<File>>, choices: Choices, cx: &mut Context<Self>) -> Self {
        Self {
            files,
            collapsed: HashSet::new(),
            arrangement: Arrangement::Unified,
            wraps: false,
            folds: true,
            choices,
            inset: 0.,
            focus: cx.focus_handle(),
            scroll: 0.,
            sideways: HashMap::new(),
            wanted: None,
            laid: None,
            is_changed: false,
            room: Room::default(),
            selection: None,
            drag: None,
            active: None,
            selected: None,
            held: None,
            menu: None,
            notes: None,
            adding: None,
            source: None,
        }
    }

    /// Shows a commit, whose files stay open.
    #[must_use]
    pub fn unfoldable(mut self) -> Self {
        self.folds = false;
        self
    }

    pub fn set_source(&mut self, source: Option<FileSource>) {
        self.source = source;
    }

    pub fn set_files(&mut self, files: Vec<Arc<File>>, cx: &mut Context<Self>) {
        if self.files == files {
            return;
        }
        self.sideways
            .retain(|path, _| files.iter().any(|file| file.path == *path));
        self.files = files;
        self.change(true, cx);
    }

    pub fn set_arrangement(&mut self, arrangement: Arrangement, cx: &mut Context<Self>) {
        if self.arrangement != arrangement {
            self.arrangement = arrangement;
            self.change(true, cx);
        }
    }

    /// Whether long lines go on below, and are not scrolled sideways.
    pub fn set_wraps(&mut self, wraps: bool, cx: &mut Context<Self>) {
        if self.wraps != wraps {
            self.wraps = wraps;
            self.change(false, cx);
        }
    }

    pub fn set_look(&mut self, choices: Choices, cx: &mut Context<Self>) {
        if self.choices != choices {
            let is_other_font = self.choices.mono != choices.mono;
            self.choices = choices;
            self.change(is_other_font, cx);
        }
    }

    /// Leaves room for what floats over the end of the page.
    pub fn set_inset(&mut self, inset: Pixels, cx: &mut Context<Self>) {
        let inset = inset.into();
        if self.inset.total_cmp(&inset).is_ne() {
            self.inset = inset;
            cx.notify();
        }
    }

    pub fn collapsed(&self) -> &HashSet<String> {
        &self.collapsed
    }

    pub fn set_collapsed(&mut self, collapsed: HashSet<String>, cx: &mut Context<Self>) {
        if self.collapsed != collapsed {
            self.collapsed = collapsed;
            self.change(true, cx);
        }
    }

    /// Opens a file and goes to it.
    pub fn show_file(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.collapsed.remove(path) {
            self.change(true, cx);
        }
        self.wanted = Some(path.to_owned());
        cx.notify();
    }

    fn change(&mut self, deselects: bool, cx: &mut Context<Self>) {
        self.is_changed = true;
        if deselects {
            self.selection = None;
            self.drag = None;
            self.menu = None;
        }
        cx.notify();
    }

    fn toggle(&mut self, path: &str, cx: &mut Context<Self>) {
        cx.emit(DiffsEvent::Pressed {
            path: path.to_owned(),
        });
        self.selected = Some(path.to_owned());
        if !self.collapsed.remove(path) {
            self.collapsed.insert(path.to_owned());
        }
        self.change(true, cx);
    }

    fn look(&self, cx: &Context<Self>) -> Look {
        let theme = cx.theme();
        let style = Style::new(theme, self.choices.clone(), Density::default());
        Look::new(theme, style)
    }

    /// Lays out what is in sight.
    fn settle(&mut self, look: &Look, fonts: &Fonts) {
        let face = look.style.code_face();
        let size = f64::from(face.size);
        let setting = Setting {
            arrangement: self.arrangement,
            wraps: self.wraps,
            width: self.room.used.width.into(),
            size,
            line_height: (size * 1.5).round(),
        };
        let view = self.view();
        let font = (face, look.style.choices.mono.clone());
        let mut before = self.laid.take();
        if before.as_ref().is_some_and(|laid| laid.font != font) {
            // What was measured is of no use any more, but the page stays where it was.
            self.selection = None;
            self.drag = None;
        }
        let held = before.as_ref().map(|laid| laid.document.hold(self.scroll));
        let is_same = |laid: &Laid| {
            !self.is_changed && laid.font == font && *laid.document.setting() == setting
        };
        let is_done = |laid: &Laid| is_same(laid) && laid.window == window_at(self.scroll, view);
        if !before.as_ref().is_some_and(is_done) {
            let is_same = before.as_ref().is_some_and(is_same);
            let (document, widths) = match before.take() {
                Some(laid) if laid.font == font => (Some(laid.document), laid.widths),
                _ => (None, Widths::new(fonts, face)),
            };
            let ruler = Measure {
                fonts,
                face,
                widths: &widths,
            };
            let mut document = match document {
                Some(document) if is_same => document,
                before => Document::new(&self.files, &self.collapsed, setting, &ruler, before),
            };
            if let Some(notes) = &self.notes {
                document.make_room(&notes.rooms);
            } else {
                document.make_room(&Rooms::default());
            }
            document.settle_at(&mut self.scroll, view, held, &ruler);
            before = Some(Laid {
                window: window_at(self.scroll, view),
                document,
                widths,
                font,
            });
        }
        self.laid = before;
        self.is_changed = false;
        if let Some(path) = self.wanted.take()
            && let Some(laid) = &self.laid
        {
            let sections = laid.document.sections();
            if let Some(section) = sections.iter().find(|section| section.file.path == path) {
                self.scroll = section.top;
                self.settle(look, fonts);
            } else {
                self.wanted = Some(path);
            }
        }
        self.keep_in_page();
    }

    fn document(&self) -> Option<&Document> {
        self.laid.as_ref().map(|laid| &laid.document)
    }

    fn view(&self) -> f64 {
        self.room.latest.height.into()
    }

    /// How far the page can be scrolled.
    fn most(&self) -> f64 {
        let view = self.view();
        let page = self.document().map_or(0., Document::height).max(view);
        page + self.inset - view
    }

    fn keep_in_page(&mut self) {
        self.scroll = self.scroll.clamp(0., self.most().max(0.));
        if let Some(laid) = &self.laid {
            for section in laid.document.sections() {
                if let Some(sideways) = self.sideways.get_mut(&section.file.path)
                    && !section.is_collapsed
                {
                    *sideways = sideways.clamp(0., section.overflow());
                }
            }
        }
    }

    fn sideways(&self, file: &File) -> f64 {
        if self.wraps {
            return 0.;
        }
        self.sideways.get(&file.path).copied().unwrap_or(0.)
    }

    /// Takes a new size at once if there was none, and later once it stays.
    fn resize(&mut self, size: Size<Pixels>, cx: &mut Context<Self>) {
        let is_first = self.room.used.width <= px(0.) || self.room.used.height <= px(0.);
        if is_first {
            self.room.used = size;
        }
        if self.room.latest == size {
            return;
        }
        self.room.latest = size;
        self.room.settling = None;
        if !is_first && !self.room.is_pressed {
            let wait = cx.background_executor().timer(SETTLED);
            self.room.settling = Some(cx.spawn(async move |diffs, cx| {
                wait.await;
                // The page may be gone by then.
                let _ = diffs.update(cx, Self::use_size);
            }));
        }
    }

    fn use_size(&mut self, cx: &mut Context<Self>) {
        self.room.settling = None;
        if self.room.used != self.room.latest {
            self.room.used = self.room.latest;
            cx.notify();
        }
    }

    /// Somebody may be moving the edge of a pane.
    fn press_anywhere(&mut self, is_pressed: bool, cx: &mut Context<Self>) {
        self.room.is_pressed = is_pressed;
        self.room.settling = None;
        if !is_pressed {
            self.use_size(cx);
        }
    }

    fn bar(&self) -> Option<Bar> {
        Bar::new(
            self.room.latest.height,
            px(self.most() as f32),
            px(self.scroll as f32),
        )
    }

    fn scroll_to(&mut self, scroll: f64, cx: &mut Context<Self>) {
        let scroll = scroll.clamp(0., self.most().max(0.));
        if self.scroll != scroll {
            self.scroll = scroll;
            self.active = None;
            self.adding = None;
            cx.notify();
        }
    }

    /// `at` is a place in the view. It tells whether anything was scrolled.
    fn wheel(
        &mut self,
        event: &ScrollEvent,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut delta = event.delta.pixel_delta(window.line_height());
        if event.modifiers.shift && delta.x == px(0.) {
            delta = point(delta.y, px(0.));
        }
        if delta.x.abs() <= delta.y.abs() {
            let before = self.scroll;
            self.scroll_to(self.scroll - f64::from(delta.y), cx);
            return self.scroll != before;
        }
        if self.wraps {
            return false;
        }
        let y = self.scroll + f64::from(at.y);
        let Some(document) = self.document() else {
            return false;
        };
        let Some(section) = document.section_at(y).map(|at| &document.sections()[at]) else {
            return false;
        };
        let (path, before) = (section.file.path.clone(), self.sideways(&section.file));
        let after = (before - f64::from(delta.x)).clamp(0., section.overflow());
        if y < section.body() || after == before {
            return false;
        }
        self.sideways.insert(path, after);
        cx.notify();
        true
    }

    fn hit(&self, at: Point<Pixels>) -> Option<Hit> {
        let document = self.document()?;
        let y = self.scroll + f64::from(at.y);
        let file = document.section_at(y);
        let sideways = file.map_or(0., |at| self.sideways(&document.sections()[at].file));
        document.hit(at.x.into(), y, self.scroll, sideways)
    }

    /// The letters, the word or the line at a place.
    fn unit_at(&self, at: Point<Pixels>, unit: Unit) -> Option<Range<Position>> {
        let Some(Hit::Text { position, letter }) = self.hit(at) else {
            return None;
        };
        let document = self.document()?;
        match unit {
            Unit::Letter => Some(position..position),
            Unit::Word => document.word(position, letter),
            Unit::Line => document.line(position),
        }
    }

    fn press(
        &mut self,
        event: &MouseDownEvent,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let unit = match event.click_count {
            0 | 1 => Unit::Letter,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        if matches!(self.hit(at), Some(Hit::Header(_))) {
            return;
        }
        let had_selection = self.selection.take().is_some();
        cx.notify();
        let Some(anchor) = self.unit_at(at, unit) else {
            return;
        };
        window.focus(&self.focus, cx);
        self.selection = Some(Selection::between(anchor.clone(), anchor.clone()));
        self.drag = Some(Drag {
            from: at,
            has_moved: false,
            dismisses: had_selection && unit == Unit::Letter,
            unit,
            anchor,
        });
    }

    fn move_mouse(&mut self, at: Point<Pixels>, is_here: bool, cx: &mut Context<Self>) {
        let hit = self.hit(at);
        if is_here || self.drag.is_some() {
            let position = match hit {
                Some(Hit::Text { position, .. }) => Some(position),
                _ => None,
            };
            self.point_at(position, cx);
        }
        let active = match hit {
            Some(Hit::Header(section)) if is_here && self.folds => {
                let document = self.document().expect("something was hit");
                Some(document.sections()[section].file.path.clone())
            }
            _ => None,
        };
        if self.active != active {
            self.active = active;
            cx.notify();
        }
        let Some(drag) = &mut self.drag else { return };
        drag.has_moved |= (at - drag.from).magnitude() >= DRAGGED;
        let (unit, anchor) = (drag.unit, drag.anchor.clone());
        if let Some(head) = self.unit_at(at, unit) {
            let selection = match unit {
                Unit::Letter => Selection {
                    anchor: anchor.start,
                    head: head.start,
                },
                Unit::Word | Unit::Line => Selection::between(anchor, head),
            };
            if self.selection != Some(selection) {
                self.selection = Some(selection);
                cx.notify();
            }
        }
    }

    fn release(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        let has_moved = drag.has_moved || (at - drag.from).magnitude() >= DRAGGED;
        if drag.dismisses && !has_moved {
            self.selection = None;
        } else if !has_moved
            && Pointer::of(cx).is_finger()
            && let Some(Hit::Text { position, .. }) = self.hit(at)
            && let Some(spot) = self.spot_at(position)
        {
            self.selection = None;
            cx.emit(DiffsEvent::Commented(spot));
        }
        cx.notify();
    }

    fn open_menu(&mut self, at: Point<Pixels>, window: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = None;
        let event = match self.hit(at) {
            Some(Hit::Header(section)) => {
                if !self.folds {
                    return;
                }
                let document = self.document().expect("something was hit");
                let path = document.sections()[section].file.path.clone();
                self.selected = Some(path.clone());
                cx.notify();
                DiffsEvent::HeaderMenu { path, at: window }
            }
            hit => {
                if let Some(Hit::Text { position, .. }) = hit {
                    self.menu = Some(position);
                }
                DiffsEvent::TextMenu { at: window }
            }
        };
        cx.emit(event);
    }

    /// Only headers have a menu for a finger. Tells whether there is one.
    fn rest_finger(
        &mut self,
        at: Point<Pixels>,
        window: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_header = self.folds && matches!(self.hit(at), Some(Hit::Header(_)));
        if is_header {
            self.open_menu(at, window, cx);
        }
        is_header
    }

    /// What copying gives now.
    pub fn copied(&self) -> Option<String> {
        let copied = self.document()?.copied(self.selection.as_ref()?);
        Some(copied).filter(|text| !text.is_empty())
    }

    /// The line that the menu was opened on.
    pub fn menu_line(&self) -> Option<String> {
        let document = self.document()?;
        let line = document.line(self.menu?)?;
        Some(document.copied(&Selection {
            anchor: line.start,
            head: line.end,
        }))
    }

    /// Selects everything. Side by side that is only the side that the mouse was used on last.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let near = self.menu.or(self.selection.map(|selection| selection.head));
        self.selection = self.document().and_then(|document| document.all(near));
        cx.notify();
    }

    fn press_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let command = keystroke.modifiers.platform || keystroke.modifiers.control;
        if command && keystroke.key.eq_ignore_ascii_case("a") {
            self.select_all(cx);
        } else if keystroke.key == "escape" && self.selection.take().is_some() {
            cx.notify();
        } else {
            return;
        }
        cx.stop_propagation();
    }
}

impl Render for Diffs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.look(cx);
        div()
            .size_full()
            .overflow_hidden()
            .bg(look.surface)
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(cx.listener(|diffs, _: &Copy, window, cx| {
                // What is written over the page has text of its own.
                if !diffs.focus.is_focused(window) {
                    cx.propagate();
                } else if let Some(text) = diffs.copied() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }))
            .on_key_down(cx.listener(|diffs, event, _, cx| diffs.press_key(event, cx)))
            .child(page::Page::new(cx.entity(), look))
            .named(names::DIFFS)
    }
}
