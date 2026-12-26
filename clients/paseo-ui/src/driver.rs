//! Uses the interface as a person would, for tests. It opens no window, so tests can run while
//! somebody works on the same machine.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, ElementId, ExternalPaths, FileDropEvent, HeadlessAppContext, KeyUpEvent,
    Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, Render, ScrollDelta, ScrollEvent, Size, TestAppContext, TouchEvent,
    TouchId, TouchPhase, VisualTestContext, Window, WindowVisibility, point, px,
};
use serde_json::Value;

use crate::device::Device;
use crate::names::Name;
use crate::question;
use crate::shell;
use crate::theme::Preference;

/// An open view and the hands to use it. Text has made-up widths, the same on every machine.
pub struct Driver {
    window: VisualTestContext,
    finger_at: Point<Pixels>,
}

impl Driver {
    pub fn open<V: Render + 'static>(
        size: Size<Pixels>,
        preference: Preference,
        view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Self {
        Self::open_on(Device::forgetful(), size, preference, view)
    }

    /// As on another device than this one.
    pub fn open_on<V: Render + 'static>(
        device: Device,
        size: Size<Pixels>,
        preference: Preference,
        view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Self {
        let app = TestAppContext::single();
        app.update(|cx| {
            shell::init(preference, device, cx);
            // A test has no system to ask.
            question::draw_in_window(cx);
        });
        Self::open_in(app, size, view)
    }

    /// One more window of the same app, in front of this one.
    pub fn open_beside<V: Render + 'static>(
        &self,
        size: Size<Pixels>,
        view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Self {
        let app: &TestAppContext = &self.window;
        Self::open_in(app.clone(), size, view)
    }

    fn open_in<V: Render + 'static>(
        mut app: TestAppContext,
        size: Size<Pixels>,
        view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Self {
        let window = app.open_window(size, view);
        let mut window = VisualTestContext::from_window(window.into(), &app);
        // Then the window also tells what a screen reader would hear.
        window.simulate_accessibility_activation();
        // Only a window in front is told about its focus.
        window.update(|window, _| {
            window.activate_window();
            window.refresh();
        });
        window.run_until_parked();
        Self {
            window,
            finger_at: Point::default(),
        }
    }

    /// Where an element is, or `None` if it is not there.
    pub fn find(&mut self, name: &Name) -> Option<Bounds<Pixels>> {
        // GPUI asks for a constant, and a test does not have many names.
        let name: &'static str = name.as_str().to_owned().leak();
        self.window.debug_bounds(name)
    }

    /// Clicks in the middle of an element.
    pub fn click(&mut self, name: &Name) {
        self.click_holding(name, Modifiers::default());
    }

    /// Clicks while these keys are held.
    pub fn click_holding(&mut self, name: &Name, keys: Modifiers) {
        let Some(place) = self.find(name) else {
            panic!("there is no {} to click", name.as_str());
        };
        self.window.simulate_click(place.center(), keys);
    }

    /// Presses the mouse on an element for some time.
    pub fn hold(&mut self, name: &Name, time: Duration) {
        self.hover(name);
        let place = self.find(name).expect("the mouse is on it").center();
        let (left, none) = (MouseButton::Left, Modifiers::default());
        self.window.simulate_mouse_down(place, left, none);
        self.wait(time);
        self.window.simulate_mouse_up(place, left, none);
    }

    /// Clicks with another button than the left one.
    pub fn click_with(&mut self, button: MouseButton, name: &Name) {
        self.hover(name);
        let place = self.find(name).expect("the mouse is on it").center();
        let none = Modifiers::default();
        self.window.simulate_mouse_down(place, button, none);
        self.window.simulate_mouse_up(place, button, none);
    }

    /// Clicks with the right button in the middle of an element.
    pub fn right_click(&mut self, name: &Name) {
        self.click_with(MouseButton::Right, name);
    }

    pub fn right_click_at(&mut self, place: Point<Pixels>) {
        let none = Modifiers::default();
        self.window.simulate_mouse_move(place, None, none);
        self.window
            .simulate_mouse_down(place, MouseButton::Right, none);
        self.window
            .simulate_mouse_up(place, MouseButton::Right, none);
    }

    pub fn click_at(&mut self, place: Point<Pixels>) {
        self.click_at_holding(place, Modifiers::default());
    }

    /// The same while these keys are held.
    pub fn click_at_holding(&mut self, place: Point<Pixels>, keys: Modifiers) {
        self.window.simulate_click(place, keys);
    }

    /// Moves the mouse to the middle of an element.
    pub fn hover(&mut self, name: &Name) {
        let Some(place) = self.find(name) else {
            panic!("there is no {} to hover over", name.as_str());
        };
        self.move_mouse(place.center());
    }

    pub fn move_mouse(&mut self, to: Point<Pixels>) {
        self.window
            .simulate_mouse_move(to, None, Modifiers::default());
        self.window.run_until_parked();
    }

    /// Presses the mouse on an element, moves it sideways point by point, and lets go.
    pub fn drag(&mut self, name: &Name, points: i16) {
        self.drag_along(name, points, |end| &mut end.x);
    }

    /// As [`Self::drag`], but downwards.
    pub fn drag_down(&mut self, name: &Name, points: i16) {
        self.drag_along(name, points, |end| &mut end.y);
    }

    /// Presses the mouse here and moves it there, without letting go.
    pub fn carry(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        let (button, none) = (MouseButton::Left, Modifiers::default());
        self.move_mouse(from);
        self.window.simulate_mouse_down(from, button, none);
        self.window.simulate_mouse_move(to, button, none);
        self.window.run_until_parked();
    }

    /// Moves on what [`Self::carry`] started.
    pub fn carry_on(&mut self, to: Point<Pixels>) {
        let (button, none) = (MouseButton::Left, Modifiers::default());
        self.window.simulate_mouse_move(to, button, none);
        self.window.run_until_parked();
    }

    /// Ends what [`Self::carry`] started.
    pub fn let_go(&mut self, at: Point<Pixels>) {
        let none = Modifiers::default();
        self.window.simulate_mouse_up(at, MouseButton::Left, none);
        self.window.run_until_parked();
    }

    fn drag_along(
        &mut self,
        name: &Name,
        points: i16,
        along: fn(&mut Point<Pixels>) -> &mut Pixels,
    ) {
        let Some(place) = self.find(name) else {
            panic!("there is no {} to drag", name.as_str());
        };
        let (start, none) = (place.center(), Modifiers::default());
        let button = MouseButton::Left;
        self.window.simulate_mouse_down(start, button, none);
        let mut end = start;
        for _ in 0..points.abs() {
            *along(&mut end) += px(f32::from(points.signum()));
            self.window.simulate_mouse_move(end, button, none);
        }
        self.window.simulate_mouse_up(end, button, none);
    }

    /// Turns the wheel over an element, downwards if `points` is positive.
    pub fn scroll(&mut self, name: &Name, points: f32) {
        self.hover(name);
        let position = self.find(name).expect("the mouse is on it").center();
        self.window.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-points))),
            ..ScrollEvent::default()
        });
        self.window.run_until_parked();
    }

    /// Puts a finger down, moves it by each of `steps` with some time between them, and leaves it
    /// there.
    pub fn touch(&mut self, from: Point<Pixels>, steps: &[(f32, f32)], every: Duration) {
        let mut position = from;
        self.finger(TouchPhase::Started, position);
        for (x, y) in steps {
            self.wait(every);
            position.x += px(*x);
            position.y += px(*y);
            self.finger(TouchPhase::Moved, position);
        }
        self.finger_at = position;
    }

    /// Moves the finger to another place.
    pub fn go_on(&mut self, to: Point<Pixels>) {
        self.finger(TouchPhase::Moved, to);
        self.finger_at = to;
    }

    /// Rests a finger on something for longer than a press takes, and lifts it.
    pub fn rest(&mut self, name: &Name) {
        let place = self.find(name).expect("nothing has this name").center();
        self.rest_at(place);
    }

    pub fn rest_at(&mut self, place: Point<Pixels>) {
        self.touch(place, &[], Duration::ZERO);
        self.wait(Duration::from_millis(501));
        self.lift(false);
    }

    /// Lifts the finger, or lets the system take it away.
    pub fn lift(&mut self, cancelled: bool) {
        let phase = if cancelled {
            TouchPhase::Cancelled
        } else {
            TouchPhase::Ended
        };
        self.finger(phase, self.finger_at);
    }

    fn finger(&mut self, phase: TouchPhase, position: Point<Pixels>) {
        self.window.simulate_event(TouchEvent {
            id: TouchId(1),
            phase,
            position,
            ..TouchEvent::default()
        });
    }

    /// Lets time pass, so that whatever moves gets on.
    pub fn wait(&mut self, time: Duration) {
        self.window.executor().advance_clock(time);
        self.window.update(|window, cx| {
            // What waits for the next frame of the screen.
            window.simulate_next_frame(cx);
            window.refresh();
        });
        self.window.run_until_parked();
    }

    /// Presses keys, as in `cmd-k` or `up up enter`.
    pub fn press(&mut self, keys: &str) {
        let os = self.window.update(|_, cx| cx.platform_info().os);
        for key in keys.split(' ') {
            self.window.simulate_keystrokes(key);
            // Enter and space press a button when they come up again.
            let keystroke = Keystroke::parse_with_os(key, os).expect("a key");
            self.window.simulate_event(KeyUpEvent { keystroke });
        }
        self.window.run_until_parked();
    }

    /// Types text into whatever has the focus.
    pub fn type_text(&mut self, text: &str) {
        self.window.simulate_input(text);
    }

    pub fn resize(&mut self, size: Size<Pixels>) {
        self.window.simulate_resize(size);
        self.window.run_until_parked();
    }

    /// Nothing of the window is to see any more, or something of it is again.
    pub fn hide(&mut self, is_hidden: bool) {
        self.window.simulate_visibility_change(match is_hidden {
            true => WindowVisibility::Hidden,
            false => WindowVisibility::Visible,
        });
        self.window.run_until_parked();
    }

    /// What a screen reader would say about an element, or `None` if it would pass over it.
    pub fn heard(&mut self, name: &Name) -> Option<Heard> {
        let tree = self
            .window
            .update(|window, _| window.debug_a11y_tree_json())?;
        let tree: Value = serde_json::from_str(&tree).expect("GPUI writes JSON");
        let nodes = tree["nodes"].as_object()?;
        let id = format!("{:?}", ElementId::from(name.shared()));
        let node = nodes.values().find(|node| node["element_id"] == id)?;
        let text = |key: &str| node["aria"][key].as_str().map(String::from);
        Some(Heard {
            role: text("role")?,
            label: text("label"),
            description: text("description"),
            value: text("value"),
            is_selected: node["aria"]["selected"] == true,
            is_on: text("toggled").map(|state| state == "True"),
        })
    }

    /// Whether keys go to an element.
    pub fn has_focus(&mut self, name: &Name) -> bool {
        let tree = self
            .window
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("the driver turned it on");
        let tree: Value = serde_json::from_str(&tree).expect("GPUI writes JSON");
        let id = format!("{:?}", ElementId::from(name.shared()));
        let focused = tree["gpui_focus"].as_str();
        focused.is_some_and(|node| tree["nodes"][node]["element_id"] == id)
    }

    /// Chooses files in the system's dialog that is open, or closes it with `None`.
    pub fn choose_files(&mut self, paths: Option<Vec<PathBuf>>) {
        self.window.simulate_path_prompt_response(|_| paths);
        self.window.run_until_parked();
    }

    /// Chooses the place for a new file in the system's dialog that is open, or closes it with `None`.
    pub fn choose_place(&mut self, path: Option<PathBuf>) {
        self.window.simulate_new_path_selection(|_| path);
        self.window.run_until_parked();
    }

    /// Drags files from another program over the window.
    pub fn drag_files(&mut self, paths: Vec<PathBuf>, to: Point<Pixels>) {
        let paths = ExternalPaths(paths.into_iter().collect());
        let entered = FileDropEvent::Entered {
            position: to,
            paths,
        };
        self.window.simulate_event(entered);
    }

    /// Moves the files of [`Self::drag_files`] on.
    pub fn move_files(&mut self, to: Point<Pixels>) {
        self.window
            .simulate_event(FileDropEvent::Pending { position: to });
    }

    /// Lets go of them.
    pub fn drop_files(&mut self, at: Point<Pixels>) {
        self.window
            .simulate_event(FileDropEvent::Submit { position: at });
    }

    /// Takes them out of the window again.
    pub fn take_files_away(&mut self) {
        self.window.simulate_event(FileDropEvent::Exited);
    }

    /// What the system was asked to open last.
    pub fn opened(&self) -> Option<PathBuf> {
        self.window.opened_path()
    }

    /// The page or the link to another program that was opened last.
    pub fn opened_url(&self) -> Option<String> {
        self.window.opened_url()
    }

    /// For what the other methods can't do.
    pub fn update<R>(&mut self, change: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let result = self.window.update(change);
        self.window.run_until_parked();
        result
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub role: String,
    pub label: Option<String>,
    pub description: Option<String>,
    pub value: Option<String>,
    pub is_selected: bool,
    /// Of what can be on or off.
    pub is_on: Option<bool>,
}

/// Something done before a picture is taken.
#[derive(Debug, Clone, Copy)]
pub enum Step {
    MoveTo(Point<Pixels>),
    /// The left button goes down, moves on to the second place, and comes up.
    Drag(Point<Pixels>, Point<Pixels>),
    /// The same, but it stays down.
    Hold(Point<Pixels>, Point<Pixels>),
    /// The left button is pressed quickly so many times.
    Click(Point<Pixels>, usize),
    /// The right button is pressed once.
    RightClick(Point<Pixels>),
    /// Goes on by so much to the right and down.
    Scroll(Point<Pixels>, Point<Pixels>),
    /// Keys that are pressed one after the other, written as in `p i n cmd-b`.
    Press(&'static str),
    /// Written into what has the focus.
    Write(&'static str),
    Wait(Duration),
}

impl Step {
    fn events(self) -> Vec<PlatformInput> {
        let button = MouseButton::Left;
        let moved = |position, pressed_button| {
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button,
                ..MouseMoveEvent::default()
            })
        };
        match self {
            Self::Wait(_) | Self::Press(_) | Self::Write(_) => Vec::new(),
            Self::MoveTo(position) => vec![moved(position, None)],
            Self::Click(position, count) => {
                let clicks = (1..=count).flat_map(|click_count| {
                    let down = MouseDownEvent {
                        button,
                        position,
                        click_count,
                        ..MouseDownEvent::default()
                    };
                    let up = MouseUpEvent {
                        button,
                        position,
                        click_count,
                        ..MouseUpEvent::default()
                    };
                    [PlatformInput::MouseDown(down), PlatformInput::MouseUp(up)]
                });
                [moved(position, None)].into_iter().chain(clicks).collect()
            }
            Self::RightClick(position) => vec![
                moved(position, None),
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Right,
                    position,
                    click_count: 1,
                    ..MouseDownEvent::default()
                }),
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Right,
                    position,
                    click_count: 1,
                    ..MouseUpEvent::default()
                }),
            ],
            Self::Hold(from, to) => {
                let mut events = Self::Drag(from, to).events();
                // Whatever starts at the first move follows at the next one.
                *events.last_mut().expect("it ends") = moved(to, Some(button));
                events
            }
            Self::Scroll(position, by) => vec![
                moved(position, None),
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta: ScrollDelta::Pixels(-by),
                    ..ScrollEvent::default()
                }),
            ],
            Self::Drag(from, to) => vec![
                moved(from, None),
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position: from,
                    click_count: 1,
                    ..MouseDownEvent::default()
                }),
                moved(to, Some(button)),
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position: to,
                    click_count: 1,
                    ..MouseUpEvent::default()
                }),
            ],
        }
    }
}

/// Draws a view with the system's own fonts and graphics, and saves it as a PNG with two pixels to
/// a point.
pub fn picture<V: Render + 'static>(
    file: &Path,
    size: Size<Pixels>,
    preference: Preference,
    view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) {
    // Whatever moves has arrived by then.
    let wait = Step::Wait(Duration::from_secs(1));
    picture_after(&[wait], file, size, preference, view);
}

/// Like [`picture`], after something was done.
pub fn picture_after<V: Render + 'static>(
    steps: &[Step],
    file: &Path,
    size: Size<Pixels>,
    preference: Preference,
    view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) {
    let fonts = gpui_platform::current_platform(true).text_system();
    let mut app = HeadlessAppContext::with_platform(
        fonts,
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    app.update(|cx| shell::init(preference, Device::forgetful(), cx));
    let window = app
        .open_window(size, |window, cx| {
            gpui::AppContext::new(cx, |cx| view(window, cx))
        })
        .expect("a window that is never shown");
    // Only a window in front is told about its focus.
    app.update_window(window.into(), |_, window, _| window.activate_window())
        .expect("the window is still there");
    app.run_until_parked();
    for step in steps {
        for event in step.events() {
            app.update_window(window.into(), |_, window, cx| {
                window.dispatch_event(event, cx)
            })
            .expect("the window is still there");
            app.run_until_parked();
        }
        match step {
            Step::Wait(time) => app.advance_clock(*time),
            Step::Write(text) => {
                for letter in text.chars() {
                    let key = Keystroke {
                        key: letter.to_string(),
                        key_char: Some(letter.to_string()),
                        ..Keystroke::default()
                    };
                    let write = |_, window: &mut Window, cx: &mut App| {
                        let up = KeyUpEvent {
                            keystroke: key.clone(),
                        };
                        window.dispatch_keystroke(key, cx);
                        window.dispatch_event(PlatformInput::KeyUp(up), cx);
                    };
                    app.update_window(window.into(), write)
                        .expect("the window is still there");
                    app.run_until_parked();
                }
            }
            Step::Press(keys) => {
                for key in keys.split(' ') {
                    let key = Keystroke::parse(key).expect("a key");
                    let press = |_, window: &mut Window, cx: &mut App| {
                        window.dispatch_keystroke(key, cx);
                    };
                    app.update_window(window.into(), press)
                        .expect("the window is still there");
                    app.run_until_parked();
                }
            }
            _ => {}
        }
        app.update_window(window.into(), |_, window, _| window.refresh())
            .expect("the window is still there");
        app.run_until_parked();
    }
    let image = app
        .capture_screenshot(window.into())
        .expect("a machine that can draw");
    image.save(file).expect("a place for the picture");
}
