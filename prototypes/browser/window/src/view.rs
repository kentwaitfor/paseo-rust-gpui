//! The page, with a bar over it and a menu that lies above it.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use browser_link::{
    Area, Ask, Buffer, Button, Cursor, Held, Key, PictureWay, Point as PagePoint, Tell, View,
};
use gpui::{
    Bounds, Context, CursorStyle, ElementInputHandler, EntityInputHandler, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, KeyUpEvent, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Render,
    RenderImage, ScrollEvent, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    UTF16Selection, Window, canvas, div, point, px, rgb, size,
};
use image::{Frame, RgbaImage};
use serde_json::json;

use crate::browser::{Browser, Pictures};

/// How high the bar is.
pub const BAR: f32 = 36.;

/// Chromium moves 53 for each step of the wheel on Linux, which is three lines in GPUI.
const LINE: f32 = 53. / 3.;

pub struct PageView {
    program: PathBuf,
    profile: PathBuf,
    address: String,
    title: String,
    state: State,
    browser: Option<Browser>,
    view: Option<View>,
    /// Where the page is in the window.
    bounds: Bounds<Pixels>,
    pictures: Option<Pictures>,
    /// The newest picture, still in the browser's memory.
    newest: Option<Buffer>,
    shown: Option<Arc<RenderImage>>,
    cursor: Cursor,
    focus: FocusHandle,
    /// Whether the pointer is over the page.
    pointed_at: bool,
    held: Modifiers,
    composing: Option<Composing>,
    menu: Option<Point<Pixels>>,
    measures: Measures,
    _reading: Task<()>,
    _asks: Task<()>,
    _subscriptions: Vec<Subscription>,
}

#[derive(PartialEq)]
enum State {
    Starting,
    Running,
    PageCrashed(String),
    BrowserGone,
}

/// The text that an input method still changes.
struct Composing {
    text: String,
    selected: Range<usize>,
    letters: Vec<Area>,
}

#[derive(Default)]
struct Measures {
    pictures: u32,
    copying: Duration,
    since: Option<Instant>,
    /// When the last key went down whose effect was not seen yet.
    typed: Option<Instant>,
    /// Whether a picture that came after that key is about to be seen.
    answered: bool,
}

impl PageView {
    pub fn new(
        program: PathBuf,
        profile: PathBuf,
        address: String,
        asks: Receiver<Ask>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let tell_focus = |view: &mut Self, window: &mut Window, _: &mut Context<Self>| {
            let focused = view.focus.is_focused(window) && window.is_window_active();
            view.ask(Ask::Focus { focused });
        };
        let subscriptions = vec![
            cx.on_focus(&focus, window, tell_focus),
            cx.on_blur(&focus, window, tell_focus),
            cx.observe_window_activation(window, tell_focus),
        ];
        let forwarding = cx.spawn(async move |view, cx| {
            while let Ok(ask) = asks.recv().await {
                let sent = view.update(cx, |view, _| {
                    if matches!(ask, Ask::KeyDown { .. } | Ask::Commit { .. }) {
                        view.typed();
                    }
                    view.ask(ask);
                });
                if sent.is_err() {
                    break;
                }
            }
        });
        let mut view = Self {
            program,
            profile,
            address,
            title: String::new(),
            state: State::Starting,
            browser: None,
            view: None,
            bounds: Bounds::default(),
            pictures: None,
            newest: None,
            shown: None,
            cursor: Cursor::default(),
            focus,
            pointed_at: false,
            held: Modifiers::default(),
            composing: None,
            menu: None,
            measures: Measures::default(),
            _reading: Task::ready(()),
            _asks: forwarding,
            _subscriptions: subscriptions,
        };
        view.start(cx);
        view
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.state = State::Starting;
        self.pictures = None;
        self.newest = None;
        match Browser::start(&self.program, &self.profile) {
            Ok((browser, tells)) => {
                self.browser = Some(browser);
                if let Some(view) = self.view {
                    self.ask(Ask::Open {
                        address: self.address.clone(),
                        view,
                        pictures: PictureWay::Files,
                    });
                }
                self._reading = cx.spawn(async move |view, cx| {
                    while let Ok(tell) = tells.recv().await {
                        if view.update(cx, |view, cx| view.told(tell, cx)).is_err() {
                            return;
                        }
                    }
                    let _ = view.update(cx, |view, cx| {
                        log(&json!({ "type": "browserGone" }));
                        view.browser = None;
                        view.state = State::BrowserGone;
                        cx.notify();
                    });
                });
            }
            Err(error) => {
                eprintln!("the browser did not start: {error}");
                self.state = State::BrowserGone;
            }
        }
        cx.notify();
    }

    fn ask(&mut self, ask: Ask) {
        if let Some(browser) = &mut self.browser {
            browser.ask(&ask);
        }
    }

    fn told(&mut self, tell: Tell, cx: &mut Context<Self>) {
        match tell {
            Tell::Picture { buffer, .. } => {
                // One that was never seen is given back unread.
                if let Some(unseen) = self.newest.replace(buffer) {
                    self.ask(Ask::PictureRead { buffer: unseen });
                }
                self.measures.answered = self.measures.typed.is_some();
                cx.notify();
                return;
            }
            Tell::Buffers {
                ref files,
                width_pixels,
                height_pixels,
            } => {
                self.newest = None;
                match Pictures::open(files, width_pixels, height_pixels) {
                    Ok(pictures) => self.pictures = Some(pictures),
                    Err(error) => eprintln!("no pictures: {error}"),
                }
                return;
            }
            Tell::Ready { .. } => {
                self.state = State::Running;
                self.ask(Ask::Focus { focused: true });
            }
            Tell::Address { ref address } => {
                self.address.clone_from(address);
                if self.state != State::Running {
                    self.state = State::Running;
                }
            }
            Tell::Title { ref title } => self.title.clone_from(title),
            Tell::Cursor { cursor } => self.cursor = cursor,
            Tell::PageCrashed { ref reason } => self.state = State::PageCrashed(reason.clone()),
            Tell::Composition { ref letters } => {
                if let Some(composing) = &mut self.composing {
                    composing.letters.clone_from(letters);
                }
            }
            Tell::Loading { .. }
            | Tell::LoadFailed { .. }
            | Tell::Result { .. }
            | Tell::WantsPage { .. } => {}
        }
        log(&tell);
        cx.notify();
    }

    fn typed(&mut self) {
        self.measures.typed.get_or_insert_with(Instant::now);
    }

    /// Called while the window is laid out.
    fn placed(&mut self, bounds: Bounds<Pixels>, scale: f32) {
        self.bounds = bounds;
        let view = View {
            width: bounds.size.width.as_f32().round() as u32,
            height: bounds.size.height.as_f32().round() as u32,
            scale,
        };
        match self.view.replace(view) {
            None => self.ask(Ask::Open {
                address: self.address.clone(),
                view,
                pictures: PictureWay::Files,
            }),
            Some(before) if before != view => self.ask(Ask::Resize { view }),
            Some(_) => {}
        }
    }

    /// Take the newest picture over from the browser.
    fn read_picture(&mut self, window: &mut Window) {
        let Some(buffer) = self.newest.take() else {
            return;
        };
        let started = Instant::now();
        let picture = self.pictures.as_ref().and_then(|pictures| {
            // GPUI wants the same order of colors that Chromium gives, whatever the type is called.
            let picture =
                RgbaImage::from_raw(pictures.width, pictures.height, pictures.read(buffer)?)?;
            Some(Arc::new(RenderImage::new(vec![Frame::new(picture)])))
        });
        self.ask(Ask::PictureRead { buffer });
        if let Some(old) = std::mem::replace(&mut self.shown, picture) {
            let _ = window.drop_image(old);
        }
        let measures = &mut self.measures;
        measures.copying += started.elapsed();
        measures.pictures += 1;
        let since = *measures.since.get_or_insert_with(Instant::now);
        if since.elapsed() >= Duration::from_secs(1) {
            log(&json!({
                "type": "speed",
                "pictures": measures.pictures as f32 / since.elapsed().as_secs_f32(),
                "copying": measures.copying.as_secs_f32() * 1000. / measures.pictures as f32,
            }));
            (measures.pictures, measures.copying, measures.since) = (0, Duration::ZERO, None);
        }
        if std::mem::take(&mut measures.answered)
            && let Some(typed) = measures.typed.take()
        {
            window.on_next_frame(move |_, _| {
                log(&json!({ "type": "typed", "milliseconds": typed.elapsed().as_secs_f32() * 1000. }));
            });
        }
    }

    fn page_point(&self, at: Point<Pixels>) -> PagePoint {
        let at = at - self.bounds.origin;
        PagePoint {
            x: at.x.as_f32(),
            y: at.y.as_f32(),
        }
    }

    fn button(
        &mut self,
        button: MouseButton,
        at: Point<Pixels>,
        pressed: bool,
        clicks: usize,
        held: Modifiers,
    ) {
        let Some(button) = page_button(button) else {
            return;
        };
        let held = page_held(held, pressed.then_some(button));
        self.ask(Ask::Button {
            at: self.page_point(at),
            button,
            pressed,
            clicks: clicks.min(3) as u8,
            held,
        });
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = Key::named(event.keystroke.key.clone());
        let modifiers = event.keystroke.modifiers;
        // With Ctrl or Command a key does something and writes nothing.
        let writes = !modifiers.control && !modifiers.platform;
        let text = event.keystroke.key_char.clone().filter(|_| writes);
        self.typed();
        self.ask(Ask::KeyDown {
            key,
            text,
            repeated: event.is_held,
            held: page_held(modifiers, None),
        });
        cx.stop_propagation();
    }

    fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let held = page_held(event.keystroke.modifiers, None);
        self.ask(Ask::KeyUp {
            key: Key::named(event.keystroke.key.clone()),
            held,
        });
        cx.stop_propagation();
    }

    fn modifiers(&mut self, now: Modifiers) {
        let before = std::mem::replace(&mut self.held, now);
        let keys = [
            ("shift", before.shift, now.shift),
            ("control", before.control, now.control),
            ("alt", before.alt, now.alt),
        ];
        for (key, was, is) in keys {
            let (key, held) = (Key::named(key), page_held(now, None));
            match (was, is) {
                (false, true) => self.ask(Ask::KeyDown {
                    key,
                    text: None,
                    repeated: false,
                    held,
                }),
                (true, false) => self.ask(Ask::KeyUp { key, held }),
                _ => {}
            }
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        if self.browser.is_none() {
            self.start(cx);
        } else {
            self.ask(Ask::Reload);
            self.state = State::Running;
        }
        cx.notify();
    }

    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_3()
            .h(px(BAR))
            .px_3()
            .bg(rgb(0x27272a))
            .text_color(rgb(0xfafafa))
            .text_sm()
            .child(
                div()
                    .id("back")
                    .child("Back")
                    .on_click(cx.listener(|view, _, _, _| view.ask(Ask::Back))),
            )
            .child(
                div()
                    .id("reload")
                    .child("Reload")
                    .on_click(cx.listener(|view, _, _, cx| view.reload(cx))),
            )
            .child(self.title.clone())
            .child(div().text_color(rgb(0xa1a1aa)).child(self.address.clone()))
    }

    fn notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let text = match &self.state {
            State::Running => return None,
            State::Starting => "The browser starts.".to_owned(),
            State::PageCrashed(reason) => format!("This page crashed ({reason})."),
            State::BrowserGone => "The browser stopped.".to_owned(),
        };
        let again = self.state != State::Starting;
        let button = div()
            .id("again")
            .px_3()
            .py_1()
            .rounded_md()
            .bg(rgb(0x3b82f6))
            .child("Reload")
            .on_click(cx.listener(|view, _, _, cx| view.reload(cx)));
        let notice = div()
            .absolute()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .bg(rgb(0x18181b))
            .text_color(rgb(0xfafafa))
            .child(text);
        Some(if again { notice.child(button) } else { notice })
    }

    fn menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let at = self.menu? - self.bounds.origin;
        Some(
            div()
                .id("menu")
                .occlude()
                .absolute()
                .left(at.x)
                .top(at.y)
                .w(px(180.))
                .p_2()
                .rounded_md()
                .shadow_lg()
                .bg(rgb(0x27272a))
                .text_color(rgb(0xfafafa))
                .text_sm()
                .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                    view.menu = None;
                    cx.notify();
                }))
                .child("A menu of the app")
                .child(
                    div()
                        .id("menu-reload")
                        .child("Reload")
                        .on_click(cx.listener(|view, _, _, cx| view.reload(cx))),
                ),
        )
    }

    fn page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let focus = self.focus.clone();
        canvas(
            {
                let entity = entity.clone();
                move |bounds, window, cx| {
                    let scale = window.scale_factor();
                    entity.update(cx, |view, _| view.placed(bounds, scale));
                }
            },
            move |bounds, (), window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
                let picture = entity.update(cx, |view, _| {
                    view.read_picture(window);
                    view.shown.clone()
                });
                if let Some(picture) = picture {
                    // While the size changes, the last picture keeps its own.
                    let pixels = picture.size(0);
                    let scale = window.scale_factor();
                    let own = size(
                        px(pixels.width.0 as f32 / scale),
                        px(pixels.height.0 as f32 / scale),
                    );
                    let place = Bounds {
                        origin: bounds.origin,
                        size: own,
                    };
                    if let Err(error) =
                        window.paint_image(place, place, Default::default(), picture, 0, false)
                    {
                        eprintln!("the picture was not drawn: {error}");
                    }
                }
            },
        )
        .size_full()
    }
}

impl Render for PageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x18181b))
            // Not from `on_hover`: that also ends when a key is pressed.
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, _| {
                let over = view.bounds.contains(&event.position);
                if std::mem::replace(&mut view.pointed_at, over) && !over {
                    view.ask(Ask::PointerLeft);
                }
            }))
            .child(self.bar(cx))
            .child(
                div()
                    .id("page")
                    .relative()
                    .flex_1()
                    .overflow_hidden()
                    .cursor(cursor_style(self.cursor))
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::key_down))
                    .on_key_up(cx.listener(Self::key_up))
                    .on_modifiers_changed(cx.listener(
                        |view, event: &gpui::ModifiersChangedEvent, _, _| {
                            view.modifiers(event.modifiers);
                        },
                    ))
                    .on_any_mouse_down(cx.listener(|view, event: &MouseDownEvent, window, cx| {
                        view.focus.focus(window, cx);
                        if event.button == MouseButton::Right {
                            view.menu = Some(event.position);
                            cx.notify();
                        } else {
                            view.button(
                                event.button,
                                event.position,
                                true,
                                event.click_count,
                                event.modifiers,
                            );
                        }
                    }))
                    .capture_any_mouse_up(cx.listener(|view, event: &MouseUpEvent, _, _| {
                        if event.button != MouseButton::Right {
                            view.button(
                                event.button,
                                event.position,
                                false,
                                event.click_count,
                                event.modifiers,
                            );
                        }
                    }))
                    .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, _| {
                        let held =
                            page_held(event.modifiers, event.pressed_button.and_then(page_button));
                        view.ask(Ask::PointerMoved {
                            at: view.page_point(event.position),
                            held,
                        });
                    }))
                    .on_scroll(cx.listener(|view, event: &ScrollEvent, _, _| {
                        let by = event.delta.pixel_delta(px(LINE));
                        let by = PagePoint {
                            x: by.x.as_f32(),
                            y: by.y.as_f32(),
                        };
                        let held = page_held(event.modifiers, None);
                        view.ask(Ask::Wheel {
                            at: view.page_point(event.position),
                            by,
                            held,
                        });
                    }))
                    .child(self.page(cx))
                    .children(self.notice(cx))
                    .children(self.menu(cx)),
            )
    }
}

impl EntityInputHandler for PageView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let units: Vec<u16> = self.composing.as_ref()?.text.encode_utf16().collect();
        String::from_utf16(units.get(range)?).ok()
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self
            .composing
            .as_ref()
            .map_or(0..0, |composing| composing.selected.clone());
        Some(UTF16Selection {
            range,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.composing
            .as_ref()
            .map(|composing| 0..composing.text.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        if self.composing.take().is_some() {
            self.ask(Ask::CancelComposition);
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        let composing = self.composing.take().is_some();
        if !text.is_empty() {
            self.typed();
            self.ask(Ask::Commit {
                text: text.to_owned(),
            });
        } else if composing {
            self.ask(Ask::CancelComposition);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if text.is_empty() {
            self.composing = None;
            self.ask(Ask::CancelComposition);
            return;
        }
        let end = text.encode_utf16().count();
        let selected = selected.unwrap_or(end..end);
        let letters = self
            .composing
            .take()
            .map(|composing| composing.letters)
            .unwrap_or_default();
        self.typed();
        self.ask(Ask::Compose {
            text: text.to_owned(),
            selected: (selected.start as u32, selected.end as u32),
        });
        self.composing = Some(Composing {
            text: text.to_owned(),
            selected,
            letters,
        });
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let letters = &self.composing.as_ref()?.letters;
        let letter = letters.get(range.start).or(letters.last())?;
        let origin = bounds.origin + point(px(letter.x), px(letter.y));
        Some(Bounds {
            origin,
            size: size(px(letter.width), px(letter.height)),
        })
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

fn page_button(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        MouseButton::Right => Some(Button::Right),
        MouseButton::Navigate(_) => None,
    }
}

fn page_held(modifiers: Modifiers, button: Option<Button>) -> Held {
    let Modifiers {
        control,
        alt,
        shift,
        platform,
        ..
    } = modifiers;
    Held {
        shift,
        control,
        alt,
        platform,
        button,
    }
}

fn cursor_style(cursor: Cursor) -> CursorStyle {
    match cursor {
        Cursor::Arrow | Cursor::Hidden => CursorStyle::Arrow,
        Cursor::Hand => CursorStyle::PointingHand,
        Cursor::Text => CursorStyle::IBeam,
        Cursor::Cross => CursorStyle::Crosshair,
        Cursor::Grab => CursorStyle::OpenHand,
        Cursor::Grabbing => CursorStyle::ClosedHand,
        Cursor::NotAllowed => CursorStyle::OperationNotAllowed,
        Cursor::ResizeColumn => CursorStyle::ResizeColumn,
        Cursor::ResizeRow => CursorStyle::ResizeRow,
    }
}

/// For the tests that run this program.
fn log(what: &impl serde::Serialize) {
    if let Err(error) = browser_link::send(&mut std::io::stdout().lock(), what) {
        eprintln!("nobody reads: {error}");
    }
}
