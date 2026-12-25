//! The view of the text of a whole file.

mod page;
mod ruler;

use std::ops::Range;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    ClipboardItem, Context, FocusHandle, KeyDownEvent, MouseDownEvent, Pixels, Point, ScrollEvent,
    SharedString, Size, Task, Window, div, point, px,
};
use paseo_content::source::{Document, Setting, Spaces, Text, Wrap};

use super::code::{self, Pieces};
use super::face::{Face, Fonts};
use super::selection::{CONTEXT, Copy};
use super::style::{Choices, Density, Style};
use crate::names::{Name, Named};
use crate::scrollbar::Bar;
use crate::theme::ActiveTheme;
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct Held {
    unit: Unit,
    /// Where it started, and what the mouse is on now.
    anchor: Range<usize>,
    head: Range<usize>,
}

impl Held {
    fn range(&self) -> Range<usize> {
        self.anchor.start.min(self.head.start)..self.anchor.end.max(self.head.end)
    }

    /// The end that moves.
    fn head(&self) -> usize {
        if self.head.start < self.anchor.start {
            self.head.start
        } else {
            self.head.end
        }
    }
}

struct Laid {
    document: Document,
    font: (Face, SharedString),
    fixed: Option<f64>,
    /// What is beside the lines.
    gutter: f32,
}

/// Shows a text that can be selected. It fills its parent, and scrolls on its own.
pub struct Source {
    name: Name,
    label: SharedString,
    text: Arc<Text>,
    form: Form,
    choices: Choices,
    colors: Arc<[Pieces]>,
    coloring: Option<Task<()>>,
    focus: FocusHandle,
    scroll: f64,
    sideways: f64,
    /// The line to go to as soon as it is known where it is.
    wanted: Option<usize>,
    room: Size<Pixels>,
    laid: Option<Laid>,
    held: Option<Held>,
    is_dragging: bool,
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
        Self {
            name,
            label: label.into(),
            text: Arc::new(Text::new(text.into())),
            form,
            choices,
            colors: Arc::new([]),
            coloring: None,
            focus: cx.focus_handle(),
            scroll: 0.,
            sideways: 0.,
            wanted: None,
            room: Size::default(),
            laid: None,
            held: None,
            is_dragging: false,
            bar_held: None,
        }
    }

    /// Finds the colors for a file with this name, while the text can already be seen.
    pub fn color_as(&mut self, path: &str, cx: &mut Context<Self>) {
        let (text, path) = (self.text.clone(), path.to_owned());
        let work = cx.background_executor().spawn(async move {
            let text = text.copied(0..text.whole().len());
            Arc::from(code::pieces(&text, &path))
        });
        self.coloring = Some(cx.spawn(async move |source, cx| {
            let colors = work.await;
            // It may be gone by then.
            let _ = source.update(cx, |source, cx| {
                source.colors = colors;
                cx.notify();
            });
        }));
    }

    /// Shows what the file says now, at the same place. Tells whether that is something else.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if self.text.whole() == text {
            return false;
        }
        self.text = Arc::new(Text::new(text.into()));
        self.laid = None;
        self.held = None;
        self.is_dragging = false;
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
        let line = number.clamp(1, self.text.line_count()) - 1;
        self.wanted = Some(line);
        let start = self.text.range(line).start;
        self.held = Some(Held {
            unit: Unit::Letter,
            anchor: start..start,
            head: start..start,
        });
        cx.notify();
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn cursor(&self) -> Cursor {
        let place = self.held.as_ref().map_or(0, Held::head);
        let line = self.text.line_at(place);
        let range = self.text.range(line);
        let before = &self.text.whole()[range.start..place.min(range.end)];
        Cursor {
            line: line + 1,
            column: before.encode_utf16().count() + 1,
        }
    }

    /// What copying gives now.
    pub fn copied(&self) -> Option<String> {
        let copied = self.text.copied(self.held.as_ref()?.range());
        Some(copied).filter(|text| !text.is_empty())
    }

    fn style(&self, cx: &Context<Self>) -> Style {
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
        let setting = self.setting(face, f32::from(room.width) - gutter);
        let mut document = match before {
            Some(laid) if laid.font == font && *laid.document.setting() == setting => laid.document,
            before => {
                let document = Document::new(self.text.clone(), setting, &ruler);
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
            let line = line.min(self.text.line_count() - 1);
            // Once it was measured what is around it.
            for _ in 0..2 {
                let middle = document.top(line) + setting.line_height / 2.;
                let most = (document.height() - view).max(0.);
                self.scroll = (middle - view / 2.).clamp(0., most);
                document.settle(&mut self.scroll, view, seen.clone(), &ruler);
            }
        }
        let most = (document.height() - view).max(0.);
        self.scroll = self.scroll.clamp(0., most);
        document.settle(&mut self.scroll, view, seen, &ruler);
        self.laid = Some(Laid {
            document,
            font,
            fixed,
            gutter,
        });
        self.keep_in_page();
    }

    fn setting(&self, face: Face, room: f32) -> Setting {
        // As CSS keeps lengths.
        let line_height = (f64::from(face.size) * 1.45 * 64.).floor() / 64.;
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
                let highest = "9".repeat(self.text.line_count().to_string().len());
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

    /// The letters, the word or the line at a place in the view.
    fn unit_at(&self, at: Point<Pixels>, unit: Unit) -> Option<Range<usize>> {
        let laid = self.laid.as_ref()?;
        let x = f64::from(f32::from(at.x) - laid.gutter - self.indent()) + self.sideways;
        let hit = laid.document.hit(x, f64::from(at.y) + self.scroll);
        Some(match unit {
            Unit::Letter => hit.place..hit.place,
            Unit::Word => laid.document.word(hit.letter),
            Unit::Line => laid.document.line(hit.letter),
        })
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
        let Some(at) = self.unit_at(at, unit) else {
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
                });
            }
        }
        cx.notify();
    }

    fn drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        // It goes on where the mouse went out.
        let beyond = |at: Pixels, room: Pixels| f64::from(at.min(px(0.)) + (at - room).max(px(0.)));
        let gutter = px(self.laid.as_ref().map_or(0., |laid| laid.gutter));
        let (x, y) = (
            beyond(at.x - gutter, self.room.width - gutter),
            beyond(at.y, self.room.height),
        );
        self.scroll_to(self.scroll + y, self.sideways + x, cx);
        let Some(unit) = self.held.as_ref().map(|held| held.unit) else {
            return;
        };
        if let Some(at) = self.unit_at(at, unit)
            && let Some(held) = &mut self.held
            && held.head != at
        {
            held.head = at;
            cx.notify();
        }
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        let end = self.text.whole().len();
        self.held = Some(Held {
            unit: Unit::Letter,
            anchor: 0..0,
            head: end..end,
        });
        cx.notify();
    }

    fn press_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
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

impl Render for Source {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.style(cx);
        div()
            .named(self.name.clone())
            .role(gpui::Role::Document)
            .aria_label(self.label.clone())
            .size_full()
            .overflow_hidden()
            .bg(cx.theme().colors.surface0)
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(cx.listener(|source, _: &Copy, _, cx| {
                if let Some(text) = source.copied() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }))
            .on_key_down(cx.listener(|source, event, _, cx| source.press_key(event, cx)))
            .child(page::Page::new(cx.entity(), style))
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
