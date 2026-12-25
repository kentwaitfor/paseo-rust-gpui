//! A terminal that a person can use.

use std::ops::Range;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, BorderStyle, Bounds, ClipboardEntry, ClipboardItem, ContentMask, Context, CursorStyle,
    DispatchPhase, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, Hitbox, HitboxBehavior, Image, KeyDownEvent, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, Subscription, Task, TextRun,
    UTF16Selection, Window, canvas, div, fill, outline, point, px, size,
};
use paseo_terminal::colors::Palette;
use paseo_terminal::drawing::{self, CellSize, Frame, Ink};
use paseo_terminal::engine::Engine;
use paseo_terminal::keyboard::{Held, Key, Modifiers, Press};
use paseo_terminal::mouse::{Button, Tracking};
use paseo_terminal::scrolling::Slider;
use paseo_terminal::search::Way;
use paseo_terminal::size::{Resize, Settling, Size};
use paseo_terminal::terminal::{Goal, Mouse, Terminal, Wish};

use web_time::Instant;

use crate::font::TerminalFont;
use crate::input::{self, SYSTEM};
use crate::picture::{Painter, Shapes, color};

/// What the terminal tells those who show it.
#[derive(Debug, Clone)]
pub enum TerminalEvent {
    /// To be sent to the program.
    Input(String),
    /// The held modifiers of [`TerminalView::hold`] were used and do not hold any more.
    HeldUsed,
    /// So many cells are drawn from now on. It comes at once, and again after each change.
    Measured(Size),
    /// The size settled, and is to be told to the daemon.
    Resize(Resize),
    /// The person pressed a button of the mouse, and so wants to use this terminal.
    Pressed,
    /// The person clicked on a link to this web page.
    Open(String),
    /// These look like paths. [`TerminalView::know_paths`] wants to hear which of them lead
    /// somewhere.
    LookUp(Vec<String>),
    /// The person clicked on one of them.
    OpenPath {
        path: String,
        /// Beside this terminal, and not in its place.
        beside: bool,
    },
    /// The person wants to search.
    Find,
    /// The person wants a menu, at this place of the window.
    Menu {
        at: Point<Pixels>,
        has_selection: bool,
    },
    /// The person pasted a picture. A program can only get the path of a file.
    PasteImage(Image),
}

pub struct TerminalView<E> {
    terminal: Terminal<E>,
    palette: Palette,
    font: TerminalFont,
    shapes: Shapes,
    focus: FocusHandle,
    held: Held,
    /// Text that an input method is still working on.
    marked: Option<String>,
    /// What an input method finds before it.
    before: &'static str,
    /// The cells, and where the first one is in the window. `None` before it was drawn once.
    grid: Option<(CellSize, Point<Pixels>)>,
    /// The width of the whole terminal, in points.
    width: f64,
    mouse: Option<Point<Pixels>>,
    /// The middle button is down, and the program does not know.
    pastes_primary: bool,
    /// What was to be seen before the program began to change more of it at once, and until when.
    kept: Option<(Frame, Duration)>,
    /// The size of which others know.
    told: Option<Size>,
    /// The size is to be told again, as the one that counts.
    claims: bool,
    settling: Settling,
    begun: Instant,
    wake: Option<(Duration, Task<()>)>,
    _subscriptions: [Subscription; 3],
}

impl<E> EventEmitter<TerminalEvent> for TerminalView<E> where E: 'static {}

impl<E: 'static> Focusable for TerminalView<E> {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl<E: Engine + 'static> TerminalView<E> {
    pub fn new(
        engine: E,
        palette: Palette,
        font: TerminalFont,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // The real size of a cell is known when it is drawn.
        const CELL: (f64, f64) = (8., 16.);
        let focus = cx.focus_handle();
        let subscriptions = [
            cx.on_focus(&focus, window, Self::check_focus),
            cx.on_blur(&focus, window, Self::check_focus),
            cx.observe_window_activation(window, Self::check_focus),
        ];
        Self {
            terminal: Terminal::new(engine, SYSTEM, CELL),
            palette,
            font,
            shapes: Shapes::default(),
            focus,
            held: Held::default(),
            marked: None,
            before: "",
            grid: None,
            width: 0.,
            mouse: None,
            pastes_primary: false,
            kept: None,
            told: None,
            claims: false,
            settling: Settling::default(),
            begun: cx.background_executor().now(),
            wake: None,
            _subscriptions: subscriptions,
        }
    }

    /// iOS shows its keyboard only for something that has a text, and its Delete does nothing where
    /// the text begins. So it always finds a space before the cursor.
    pub fn with_text_for_phones(mut self) -> Self {
        self.before = " ";
        self
    }

    pub fn terminal(&self) -> &Terminal<E> {
        &self.terminal
    }

    pub fn write(&mut self, output: &[u8], cx: &mut Context<Self>) {
        const LONGEST: Duration = Duration::from_secs(1);
        let now = self.now(cx);
        let before = (self.kept.is_none()).then(|| self.frame(now)).flatten();
        self.terminal.write(output, now);
        if !self.terminal.engine().modes().synchronized {
            self.kept = None;
        } else if let Some(frame) = before {
            self.kept = Some((frame, now + LONGEST));
        }
        self.changed(cx);
    }

    /// See [`Terminal::begin_replay`].
    pub fn begin_replay(&mut self, size: Option<Size>, cx: &mut Context<Self>) {
        let now = self.now(cx);
        self.kept = None;
        self.terminal.begin_replay(size, now);
        self.changed(cx);
    }

    pub fn end_replay(&mut self, cx: &mut Context<Self>) {
        self.terminal.end_replay();
        self.changed(cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        let now = self.now(cx);
        self.kept = None;
        self.terminal.clear(now);
        self.changed(cx);
    }

    pub fn set_palette(&mut self, palette: Palette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_font(&mut self, font: TerminalFont, cx: &mut Context<Self>) {
        if font != self.font {
            self.font = font;
            self.told = None;
            cx.notify();
        }
    }

    /// The size of this terminal is the one that counts, also if others show the same program.
    pub fn claim_size(&mut self, cx: &mut Context<Self>) {
        self.claims = true;
        cx.notify();
    }

    /// These modifiers go with the next key.
    pub fn hold(&mut self, held: Held) {
        self.held = held;
    }

    /// A button over the keyboard of a phone. The view stays where it is.
    pub fn press_button(&mut self, key: Key, cx: &mut Context<Self>) {
        let held = self.use_held(cx);
        cx.emit(TerminalEvent::Input(self.terminal.press_button(key, held)));
    }

    fn use_held(&mut self, cx: &mut Context<Self>) -> Held {
        if self.held != Held::default() {
            cx.emit(TerminalEvent::HeldUsed);
        }
        std::mem::take(&mut self.held)
    }

    /// For the menu, and for text that did not come from the clipboard.
    pub fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if !text.is_empty() {
            let now = self.now(cx);
            let text = self.terminal.paste(text, now);
            self.send(text, cx);
        }
    }

    /// For what comes later than the person asked for it. The view stays where it is.
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        cx.emit(TerminalEvent::Input(self.terminal.as_pasted(text)));
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.terminal.select_all();
        self.changed(cx);
    }

    /// Selects the next match. An empty text ends the search.
    pub fn search(&mut self, text: &str, way: Way, cx: &mut Context<Self>) {
        let now = self.now(cx);
        self.terminal.search(text, way, now);
        self.changed(cx);
    }

    /// What was found last stays selected.
    pub fn stop_search(&mut self, cx: &mut Context<Self>) {
        self.terminal.stop_search();
        self.changed(cx);
    }

    /// How large the bar for searching is, which lies over a corner at the right.
    pub fn set_bar(&mut self, size: gpui::Size<Pixels>, cx: &mut Context<Self>) {
        let left = self.width - f64::from(size.width);
        self.terminal.set_bar(size.height.into(), left);
        self.changed(cx);
    }

    /// From the clipboard.
    pub fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            self.paste_item(item, cx);
        }
    }

    fn paste_item(&mut self, item: ClipboardItem, cx: &mut Context<Self>) {
        match item.text().filter(|text| !text.is_empty()) {
            Some(text) => self.paste_text(&text, cx),
            None => {
                let image = item.into_entries().find_map(|entry| match entry {
                    ClipboardEntry::Image(image) => Some(image),
                    _ => None,
                });
                if let Some(image) = image {
                    cx.emit(TerminalEvent::PasteImage(image));
                }
            }
        }
    }

    /// To the clipboard.
    pub fn copy(&self, cx: &mut Context<Self>) {
        let text = self.terminal.selected_text();
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// The answer to [`TerminalEvent::LookUp`].
    pub fn know_paths(
        &mut self,
        asked: &[String],
        leads: impl Fn(&str) -> bool,
        cx: &mut Context<Self>,
    ) {
        self.terminal.know_paths(asked, leads);
        self.changed(cx);
    }

    // Time

    fn now(&self, cx: &App) -> Duration {
        cx.background_executor().now() - self.begun
    }

    /// To be called after everything that can change the picture.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.terminal.check_link();
        if let Some(paths) = self.terminal.new_paths() {
            cx.emit(TerminalEvent::LookUp(paths));
        }
        self.terminal.check_bar();
        self.set_alarm(cx);
        cx.notify();
    }

    fn set_alarm(&mut self, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let kept = self.kept.as_ref().map(|(_, until)| *until);
        let times = [self.terminal.wake_at(now), self.settling.wake_at(), kept];
        let Some(at) = times.into_iter().flatten().min() else {
            self.wake = None;
            return;
        };
        if self.wake.as_ref().is_some_and(|(set, _)| *set == at) {
            return;
        }
        let timer = cx.background_executor().timer(at.saturating_sub(now));
        let task = cx.spawn(async move |view, cx| {
            timer.await;
            // The terminal may be gone.
            let _ = view.update(cx, Self::wake);
        });
        self.wake = Some((at, task));
    }

    fn wake(&mut self, cx: &mut Context<Self>) {
        // This runs in the task, which has to end by itself.
        if let Some((_, task)) = self.wake.take() {
            task.detach();
        }
        let now = self.now(cx);
        self.terminal.tick(now);
        self.kept.take_if(|(_, until)| *until <= now);
        if let Some(resize) = self.settling.settled(now) {
            cx.emit(TerminalEvent::Resize(resize));
        }
        self.changed(cx);
    }

    // Keys and text

    fn check_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let focused = self.focus.is_focused(window) && window.is_window_active();
        if let Some(report) = self.terminal.focus(focused, now) {
            self.send(report, cx);
        }
        self.changed(cx);
    }

    /// Whatever it is, it uses up the held modifiers.
    fn send(&mut self, text: String, cx: &mut Context<Self>) {
        if !text.is_empty() {
            let held = self.use_held(cx);
            cx.emit(TerminalEvent::Input(self.terminal.with_held(text, held)));
        }
        self.changed(cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((key, modifiers)) = input::key(&event.keystroke) else {
            return;
        };
        let text = event.keystroke.key_char.as_deref();
        let commands = modifiers.control || modifiers.alt || modifiers.meta;
        if matches!(key, Key::Char(_)) && !commands && text.is_some() {
            // It comes as text, which an input method can change.
            return;
        }
        let press = Press {
            key,
            modifiers,
            text,
        };
        if self.press(press, cx) {
            cx.stop_propagation();
        }
    }

    /// Whether the key was used.
    fn press(&mut self, press: Press, cx: &mut Context<Self>) -> bool {
        let now = self.now(cx);
        let Some(wish) = self.terminal.press_key(press, self.held, now) else {
            return false;
        };
        match wish {
            Wish::Send(keys) => self.send(keys, cx),
            Wish::SendHeld(keys) => {
                self.use_held(cx);
                self.send(keys, cx);
            }
            Wish::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Wish::Paste => self.paste(cx),
            Wish::Find => cx.emit(TerminalEvent::Find),
            Wish::Nothing => {}
        }
        self.changed(cx);
        true
    }

    fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let mut characters = text.chars();
        if let (Some(only), None) = (characters.next(), characters.next())
            && self.held != Held::default()
        {
            let press = Press {
                key: Key::Char(only),
                modifiers: Modifiers::NONE,
                text: Some(text),
            };
            self.press(press, cx);
            return;
        }
        let now = self.now(cx);
        let text = self.terminal.typed(text.into(), now);
        self.send(text, cx);
    }

    // The mouse

    fn place(&self, at: Point<Pixels>, modifiers: gpui::Modifiers) -> Option<Mouse> {
        let (_, origin) = self.grid?;
        let place = at - origin;
        Some(Mouse {
            x: f64::from(place.x),
            y: f64::from(place.y),
            modifiers: input::modifiers(modifiers),
        })
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mouse) = self.place(event.position, event.modifiers) else {
            return;
        };
        cx.emit(TerminalEvent::Pressed);
        self.focus.focus(window, cx);
        let Some(button) = input::button(event.button) else {
            return;
        };
        let now = self.now(cx);
        self.terminal.press_link();
        let reports = self.terminal.engine().modes().tracking != Tracking::Off;
        self.pastes_primary = button == Button::Middle && (!reports || event.modifiers.shift);
        let clicks = event.click_count;
        let sent = self
            .terminal
            .press_mouse(button, mouse, clicks, self.width, now);
        self.send(sent.unwrap_or_default(), cx);
        if button == Button::Right {
            cx.emit(TerminalEvent::Menu {
                at: event.position,
                has_selection: self.terminal.has_selection(),
            });
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, over: bool, cx: &mut Context<Self>) {
        let Some(mouse) = self.place(event.position, event.modifiers) else {
            return;
        };
        let was_over = self.mouse.is_some();
        self.mouse = over.then_some(event.position);
        let button = event.pressed_button;
        if !over && !was_over && button.is_none() {
            return;
        }
        let now = self.now(cx);
        let button = button.and_then(input::button);
        let sent = self.terminal.move_mouse(button, mouse, over, now);
        self.send(sent.unwrap_or_default(), cx);
    }

    /// It left the window.
    fn mouse_exit(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.mouse.take()
            && let Some(mouse) = self.place(at, gpui::Modifiers::none())
        {
            let now = self.now(cx);
            self.terminal.move_mouse(None, mouse, false, now);
            self.changed(cx);
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, over: bool, cx: &mut Context<Self>) {
        let Some(mouse) = self.place(event.position, event.modifiers) else {
            return;
        };
        let Some(button) = input::button(event.button) else {
            return;
        };
        let now = self.now(cx);
        if let Some(keys) = self.terminal.release_mouse(button, mouse, now) {
            self.send(keys, cx);
        }
        // The right button is for the menu.
        if let Some(goal) = self.terminal.release_link(mouse)
            && over
            && button != Button::Right
        {
            let beside = event.modifiers.control || event.modifiers.platform;
            cx.emit(match goal {
                Goal::Page(page) => TerminalEvent::Open(page),
                Goal::Path(path) => TerminalEvent::OpenPath { path, beside },
            });
        }
        if button == Button::Middle && std::mem::take(&mut self.pastes_primary) && over {
            self.paste_primary(cx);
        }
        if button == Button::Left {
            self.offer_primary(cx);
        }
        self.changed(cx);
    }

    /// On Linux, what was selected last can be pasted with the middle button.
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn offer_primary(&self, cx: &App) {
        let text = self.terminal.selected_text();
        if !text.is_empty() {
            cx.write_to_primary(ClipboardItem::new_string(text));
        }
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn paste_primary(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_primary() {
            self.paste_item(item, cx);
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    fn offer_primary(&self, _: &App) {}

    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    fn paste_primary(&mut self, _: &mut Context<Self>) {}

    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(mouse) = self.place(event.position, event.modifiers) else {
            return;
        };
        let (turn, now) = (input::turn(event.delta), self.now(cx));
        if turn.up == 0. {
            return;
        }
        // The held modifiers wait for something else.
        if let Some(sent) = self.terminal.turn_wheel(turn, mouse, now) {
            cx.emit(TerminalEvent::Input(sent));
        }
        self.changed(cx);
    }

    // The picture

    /// Makes the terminal as large as the space for it.
    fn fit(&mut self, bounds: Bounds<Pixels>, scale: f32, cx: &mut Context<Self>) {
        let Some(cell) = self.font.cell(scale, cx) else {
            return;
        };
        // A cell begins at a pixel.
        let origin = bounds
            .origin
            .map(|side| px((f32::from(side) * scale).round() / scale));
        if self
            .grid
            .as_ref()
            .is_none_or(|(earlier, _)| *earlier != cell)
        {
            self.shapes.clear();
        }
        let (width, height) = cell.in_points();
        self.grid = Some((cell, origin));
        self.width = f64::from(bounds.size.width);
        self.terminal.set_cell((width.into(), height.into()));
        let space = bounds.size.map(f32::from);
        let scrollbar = Slider::WIDTH as f32;
        let fitting = Size::fitting(space.width, space.height, (width, height), scrollbar);
        let Some(size) = fitting.filter(|_| !self.terminal.is_replaying()) else {
            return;
        };
        let now = self.now(cx);
        self.terminal.resize(size, now);
        let claims = std::mem::take(&mut self.claims);
        if self.told != Some(size) {
            cx.emit(TerminalEvent::Measured(size));
        }
        if claims || self.told != Some(size) {
            self.told = Some(size);
            let resize = Resize {
                size,
                claims,
                forced: claims,
            };
            self.settling.change(resize, now);
        }
        self.set_alarm(cx);
    }

    fn frame(&self, now: Duration) -> Option<Frame> {
        let (cell, _) = self.grid.as_ref()?;
        let situation = self.terminal.situation(now);
        let screen = self.terminal.screen();
        Some(drawing::draw(&screen, &self.palette, cell, &situation))
    }

    fn cursor_style(&self, window: &Window) -> CursorStyle {
        let reports = self.terminal.engine().modes().tracking != Tracking::Off;
        let on_scrollbar = || {
            let (at, (_, origin)) = self.mouse.zip(self.grid)?;
            let x = f64::from(at.x - origin.x);
            Some(x >= self.width - Slider::WIDTH)
        };
        if on_scrollbar() == Some(true) {
            CursorStyle::Arrow
        } else if self.terminal.is_on_link() {
            CursorStyle::PointingHand
        } else if reports {
            CursorStyle::Arrow
        } else if window.modifiers().alt {
            CursorStyle::Crosshair
        } else {
            CursorStyle::IBeam
        }
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let now = self.now(cx);
        let Some((cell, origin)) = self.grid else {
            return;
        };
        let new;
        let frame = match &self.kept {
            Some((frame, _)) => frame,
            None => {
                new = self.frame(now).unwrap_or_default();
                &new
            }
        };
        let painter = Painter {
            origin,
            cell: &cell,
            font: &self.font,
            shapes: &self.shapes,
        };
        painter.paint(frame, window, cx);
        self.paint_marks(&cell, origin, bounds.right(), window);
        self.paint_slider(bounds, origin, now, window);
        self.paint_marked(&cell, origin, window, cx);
    }

    /// What the search found, and at the right where it is in all of the text.
    fn paint_marks(
        &self,
        cell: &CellSize,
        origin: Point<Pixels>,
        right: Pixels,
        window: &mut Window,
    ) {
        const LINE: Pixels = px(1.);
        let ink = |chosen| {
            let [yellow, blue] = [3, 4].map(|number| self.palette.numbered(number));
            color(Ink {
                color: if chosen { blue } else { yellow },
                alpha: 1.,
            })
        };
        let (width, height) = cell.in_points();
        for mark in self.terminal.marks() {
            let columns = mark.columns;
            let left = px(columns.start as f32 * width);
            let place = Bounds {
                origin: origin + point(left, px(mark.row as f32 * height)),
                size: size(px((columns.len() as f32 * width).round()), px(height)),
            };
            // The line is around it.
            let around = place.dilate(LINE);
            window.paint_quad(outline(around, ink(mark.chosen), BorderStyle::Solid));
        }
        // In the middle third of the scrollbar, whose first pixel is a border.
        let pixels = (Slider::WIDTH as f32 * cell.scale).round() - 1.;
        let (before, middle) = ((pixels / 3.).floor(), (pixels / 3.).ceil());
        let left = right - px(Slider::WIDTH as f32) + px((1. + before) / cell.scale);
        let rows = cell.height * self.terminal.engine().size().rows();
        for zone in self.terminal.zones(rows, cell.scale) {
            let area = Bounds {
                origin: point(left, origin.y + px(zone.top as f32 / cell.scale)),
                size: size(px(middle), px(zone.height as f32)).map(|side| side / cell.scale),
            };
            window.paint_quad(fill(area, ink(zone.chosen)));
        }
    }

    fn paint_slider(
        &self,
        bounds: Bounds<Pixels>,
        origin: Point<Pixels>,
        now: Duration,
        window: &mut Window,
    ) {
        let Some((slider, opacity)) = self.terminal.slider(now) else {
            return;
        };
        let left = bounds.right() - px(Slider::WIDTH as f32);
        let is_under_mouse = self
            .mouse
            .is_some_and(|at| at.x >= left && slider.is_at(f64::from(at.y - origin.y)));
        let strength = match (self.terminal.is_sliding(), is_under_mouse) {
            (true, _) => 0.5,
            (_, true) => 0.4,
            _ => 0.2,
        };
        let ink = Ink {
            color: self.palette.foreground,
            alpha: strength * opacity,
        };
        let area = Bounds {
            origin: point(left, origin.y + px(slider.top as f32)),
            size: size(px(Slider::WIDTH as f32), px(slider.height as f32)),
        };
        window.paint_quad(fill(area, color(ink)));
    }

    fn paint_marked(
        &self,
        cell: &CellSize,
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some((marked, at)) = self.marked.as_ref().zip(self.typing_bounds(cell, origin)) else {
            return;
        };
        let run = TextRun {
            len: marked.len(),
            font: self.font.font(false, false),
            color: gpui::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let texts = window.text_system();
        let line = texts.shape_line(marked.clone().into(), px(self.font.size()), &[run], None);
        let area = Bounds {
            size: size(line.width(), at.size.height),
            ..at
        };
        window.paint_quad(fill(area, gpui::black()));
        let align = gpui::TextAlign::Left;
        // Without the text the person still sees where it goes.
        let _ = line.paint(at.origin, at.size.height, align, None, window, cx);
    }

    /// The cell where typed text goes.
    fn typing_bounds(&self, cell: &CellSize, origin: Point<Pixels>) -> Option<Bounds<Pixels>> {
        let (row, column) = self.terminal.typing_place()?;
        let (width, height) = cell.in_points();
        Some(Bounds {
            origin: origin + point(px(column as f32 * width), px(row as f32 * height)),
            size: size(px(width), px(height)),
        })
    }

    fn listen(view: &Entity<Self>, hitbox: &Hitbox, window: &mut Window) {
        let (this, area) = (view.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && area.is_hovered(window) {
                this.update(cx, |view, cx| view.mouse_down(event, window, cx));
                // The terminal decides about the focus.
                window.prevent_default();
                cx.stop_propagation();
            }
        });
        let this = view.clone();
        window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| {
            this.update(cx, |view, cx| view.mouse_exit(cx));
        });
        // The mouse may leave the terminal while a button is down.
        let (this, area) = (view.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                let over = area.is_hovered(window);
                this.update(cx, |view, cx| view.mouse_move(event, over, cx));
            }
        });
        let (this, area) = (view.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                let over = area.is_hovered(window);
                this.update(cx, |view, cx| view.mouse_up(event, over, cx));
            }
        });
        let (this, area) = (view.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && area.should_handle_scroll(window) {
                this.update(cx, |view, cx| view.wheel(event, cx));
                cx.stop_propagation();
            }
        });
    }
}

impl<E: Engine + 'static> Render for TerminalView<E> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.terminal.is_fading(self.now(cx)) {
            window.request_animation_frame();
        }
        let (fitted, painted) = (cx.entity(), cx.entity());
        let background = Ink {
            color: self.palette.background,
            alpha: 1.,
        };
        div()
            .debug_selector(|| "terminal-surface".into())
            .id("terminal-surface")
            .key_context("Terminal")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            // Alt changes how the mouse looks.
            .on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()))
            .size_full()
            .overflow_hidden()
            .bg(color(background))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let scale = window.scale_factor();
                        fitted.update(cx, |view, cx| view.fit(bounds, scale, cx));
                        window.insert_hitbox(bounds, HitboxBehavior::Normal)
                    },
                    move |bounds, hitbox, window, cx| {
                        Self::listen(&painted, &hitbox, window);
                        let focus = painted.read(cx).focus.clone();
                        let handler = ElementInputHandler::new(bounds, painted.clone());
                        window.handle_input(&focus, handler, cx);
                        painted.update(cx, |view, cx| {
                            window.set_cursor_style(view.cursor_style(window), &hitbox);
                            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                                view.paint(bounds, window, cx);
                            });
                        });
                    },
                )
                .size_full(),
            )
    }
}

/// The terminal has no text of its own to change. An input method only gets a place to work.
impl<E: Engine + 'static> EntityInputHandler for TerminalView<E> {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        if self.before.is_empty() {
            return None;
        }
        let marked = self.marked.as_deref().unwrap_or_default();
        let text: Vec<_> = self
            .before
            .encode_utf16()
            .chain(marked.encode_utf16())
            .collect();
        String::from_utf16(text.get(range)?).ok()
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let marked = self.marked.as_deref().unwrap_or_default();
        (!self.before.is_empty()).then(|| self.before.len() + marked.encode_utf16().count())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let marked = self.marked.as_deref().filter(|_| !self.before.is_empty());
        let end = self.before.len() + marked.map_or(0, |marked| marked.encode_utf16().count());
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let marked = self.marked.as_ref()?;
        Some(self.before.len()..self.before.len() + marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(marked) = self.marked.take() {
            self.type_text(&marked, cx);
        }
    }

    fn paste(&mut self, item: ClipboardItem, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_item(item, cx);
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_marked = self.marked.take().is_some();
        let key = match text {
            "" if !self.before.is_empty() && !was_marked && range.is_some() => Some(Key::Backspace),
            "\n" if !self.before.is_empty() => Some(Key::Enter),
            _ => None,
        };
        match key {
            Some(key) => self.press_button(key, cx),
            None => self.type_text(text, cx),
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = Some(text.to_owned()).filter(|text| !text.is_empty());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (cell, origin) = self.grid.as_ref()?;
        self.typing_bounds(cell, *origin)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
