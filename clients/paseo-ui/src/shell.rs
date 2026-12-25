//! What fills a window: the sidebar beside or over the main area.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Bounds, Context, CursorStyle, Div, Entity, EventEmitter, FocusHandle,
    IntoElement, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, ScrollEvent, ScrollSource, Subscription, Task, TouchEvent, TouchId, TouchPhase,
    WeakEntity, Window, actions, canvas, div, point, px,
};

use crate::content;
use crate::control::Press;
use crate::device::Device;
use crate::floating::Side;
use crate::font;
use crate::grab::{follow_mouse, moves_window};
use crate::layout::{
    Header, Insets, Intent, Layout, Overlay, Placement, Sizing, ToggleOwner, Viewport, arrange,
    sidebar_width,
};
use crate::names::{self, Name, Named};
use crate::pointer::Pointer;
use crate::question;
use crate::scroller;
use crate::sheet::{self, Filling, Form, Gone};
use crate::shortcut::Keyboard;
use crate::sidebar;
use crate::slide::Slide;
use crate::startup::splash;
use crate::storage::{Kept, Panels};
use crate::swipe::{self, Step, Swipe};
use crate::theme::{self, ActiveTheme, Preference};
use crate::toast::{self, Toasts};
use crate::welcome::welcome;
use crate::window_buttons::{self, WindowButtons};

actions!(
    shell,
    [ToggleSidebar, ToggleSettings, FocusNext, FocusPrevious]
);

/// Sets up what every window needs.
pub fn init(preference: Preference, device: Device, cx: &mut App) {
    let keyboard = device.keyboard;
    cx.set_global(keyboard);
    cx.set_global(device.pointer);
    cx.set_global(Kept(device.storage));
    font::init(cx);
    sheet::init(cx);
    theme::init(preference, cx);
    question::init(cx);
    toast::init(cx);
    content::init(keyboard, cx);
    let toggle = |keys| KeyBinding::new(keys, ToggleSidebar, None);
    cx.bind_keys([toggle(match keyboard {
        Keyboard::Mac => "cmd-b",
        Keyboard::Other => "ctrl-b",
    })]);
    let settings = match keyboard {
        Keyboard::Mac => "cmd-,",
        Keyboard::Other => "ctrl-,",
    };
    cx.bind_keys([
        KeyBinding::new(settings, ToggleSettings, None),
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
    ]);
}

/// The space that macOS needs for the window's buttons.
const WINDOW_BUTTONS_WIDTH: f32 = 78.;
const WINDOW_BUTTONS_HEIGHT: f32 = 45.;
/// How far the pointer moves before the sidebar follows it.
const DRAG_THRESHOLD: Pixels = px(6.);
const HIGHLIGHT_DELAY: Duration = Duration::from_millis(100);
/// Paseo's app for phones and tablets differs from its web app in a few places.
const MOBILE_APP: bool = cfg!(target_os = "ios");

/// What fills the main area.
#[derive(Clone)]
pub struct Screen {
    /// Beside the button that opens the sidebar, and as high as the line at the top.
    pub header: Option<AnyView>,
    /// Everything below that line.
    pub body: AnyView,
}

/// What the window looks like for something that fills it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// As narrow as a phone.
    pub is_compact: bool,
    pub sizing: Sizing,
    /// What the system covers.
    pub insets: Insets,
    /// How far down the window's own buttons reach at its left. There are none if this is 0.
    pub buttons_below: f32,
    /// How far the window's own buttons reach into the line at its top, from the left and from the
    /// right.
    pub buttons_beside: (f32, f32),
}

/// The root of every window. The screens come into it.
pub struct Shell {
    stage: Stage,
    screen: Option<Screen>,
    /// In place of the sidebar and the main area.
    front: Option<AnyView>,
    workspaces: Option<AnyView>,
    sheet: Option<OpenSheet>,
    toasts: Entity<Toasts>,
    /// Below the header there is a row of tabs.
    has_tabs: bool,
    has_usage: bool,
    /// None to ask the window.
    window_buttons: Option<WindowButtons>,
    scrollers_keep_fingers: bool,
    intent: Intent,
    /// As they were last kept.
    panels: Panels,
    slide: Slide,
    /// When `slide` was last looked at.
    looked_at: Duration,
    swipe: Option<Swipe>,
    /// The window as it was last drawn.
    viewport: Option<Viewport>,
    /// The time since the window opened.
    clock: Box<dyn Fn(&App) -> Duration>,
    resize: Option<Resize>,
    edge: Edge,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

struct OpenSheet {
    view: AnyView,
    focus: FocusHandle,
    _gone: Subscription,
}

/// What the user wants, and the shell can't do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// To type where a daemon is.
    DirectConnection,
    OpenSettings,
    /// By the key, which also leaves them.
    ToggleSettings,
}

impl EventEmitter<Asked> for Shell {}

/// How far the start got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Starting,
    /// There is no daemon to show.
    Welcome,
    Started,
}

/// Somebody holds the edge of the sidebar.
#[derive(Debug, Clone, Copy)]
enum Resize {
    Pressed { at: Pixels },
    Moving { from: Pixels, width: f32 },
}

/// Whether the sidebar's edge shows that it can be moved.
enum Edge {
    Plain,
    Waiting { _highlight: Task<()> },
    Highlighted,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let opened = cx.background_executor().now();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Paseo's app for tablets starts without the sidebar.
        let panels = Panels::read(&*Kept::of(cx), !MOBILE_APP);
        Self {
            stage: Stage::Starting,
            screen: None,
            front: None,
            workspaces: None,
            sheet: None,
            toasts: Toasts::of(cx),
            has_tabs: false,
            has_usage: true,
            window_buttons: None,
            scrollers_keep_fingers: MOBILE_APP,
            intent: Intent {
                sidebar_open: panels.sidebar_open,
                sidebar_width: panels.sidebar_width,
                touch: Pointer::of(cx).is_finger(),
                ..Intent::default()
            },
            panels,
            slide: Slide::OUT,
            looked_at: Duration::ZERO,
            swipe: None,
            viewport: None,
            clock: Box::new(move |cx| cx.background_executor().now() - opened),
            resize: None,
            edge: Edge::Plain,
            focus,
            _subscriptions: [
                cx.observe_window_appearance(window, |_, window, cx| {
                    theme::follow_system(window, cx);
                }),
                // No finger is left half way, also not in the picture of the app that iOS keeps.
                cx.observe_window_activation(window, |shell, window, cx| {
                    if !window.is_window_active() && shell.swipe.take().is_some() {
                        shell.slide = shell.slide.arrived();
                        cx.notify();
                    }
                }),
                // Otherwise no key would reach the shell after a pressed button went away.
                cx.on_focus_lost(window, |shell, window, cx| {
                    let sheet = shell.sheet.as_ref().map(|sheet| &sheet.focus);
                    window.focus(sheet.unwrap_or(&shell.focus), cx);
                }),
            ],
        }
    }

    /// Puts the window's buttons where another system has them.
    pub fn set_window_buttons(&mut self, buttons: WindowButtons, cx: &mut Context<Self>) {
        self.window_buttons = Some(buttons);
        cx.notify();
    }

    /// Whether what scrolls sideways keeps the fingers that start on it, as in the app for phones.
    pub fn let_scrollers_keep_fingers(&mut self, keep: bool) {
        self.scrollers_keep_fingers = keep;
    }

    /// Replaces the logo with the screens.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Started;
        cx.notify();
    }

    /// Replaces the logo with the ways to connect, as long as there is no daemon to show.
    pub fn welcome(&mut self, cx: &mut Context<Self>) {
        if self.stage == Stage::Starting {
            self.stage = Stage::Welcome;
            cx.notify();
        }
    }

    /// Shows the ways to connect again, because the app knows no daemon any more.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Welcome;
        self.screen = None;
        self.workspaces = None;
        cx.notify();
    }

    /// Fills the main area, in place of what was there.
    pub fn show(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.screen = Some(screen);
        cx.notify();
    }

    /// Tells whether the screen starts with a row of tabs, which short messages leave free.
    pub fn show_tabs(&mut self, has_tabs: bool, cx: &mut Context<Self>) {
        if self.has_tabs != has_tabs {
            self.has_tabs = has_tabs;
            cx.notify();
        }
    }

    /// Fills the window, in place of the sidebar and the main area, until [`Self::leave_front`].
    /// It has to keep clear of what [`Self::room`] says.
    pub fn show_in_front(&mut self, view: AnyView, window: &mut Window, cx: &mut Context<Self>) {
        self.front = Some(view);
        // Whatever had it can't be seen any more.
        window.focus(&self.focus, cx);
        self.swipe = None;
        cx.notify();
    }

    /// Shows the sidebar and the main area again, as they were.
    pub fn leave_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.front.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub const fn has_front(&self) -> bool {
        self.front.is_some()
    }

    pub fn room(&self, window: &Window) -> Room {
        let viewport = viewport(window);
        let layout = arrange(&viewport, &self.intent);
        let (buttons_below, buttons_beside) = match self.window_buttons(window) {
            WindowButtons::System => (WINDOW_BUTTONS_HEIGHT, (WINDOW_BUTTONS_WIDTH, 0.)),
            WindowButtons::Drawn => (0., (0., window_buttons::ALL)),
            WindowButtons::Outside => (0., (0., 0.)),
        };
        Room {
            is_compact: layout.compact,
            sizing: layout.sizing,
            insets: viewport.safe_area,
            buttons_below,
            buttons_beside,
        }
    }

    /// Shows something over everything else, until the user or `filling` itself is done with it.
    pub fn open_sheet<F: Filling>(
        &mut self,
        name: Name,
        filling: Entity<F>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sheet = cx.new(|cx| Form::new(name, filling, window, cx));
        self.sheet = Some(OpenSheet {
            focus: sheet.read(cx).focus().clone(),
            _gone: cx.subscribe(&sheet, |shell, _, Gone, cx| {
                shell.sheet = None;
                cx.notify();
            }),
            view: sheet.into(),
        });
        // A finger that holds the sidebar has something else below it now.
        self.swipe = None;
        cx.notify();
    }

    /// Puts the list of workspaces into the sidebar. It fills all that scrolls there and scrolls by
    /// itself. First comes [`Self::top_of_list`], then its title and the rows, and at the end room
    /// for [`covered_end_of_list`].
    pub fn list_workspaces(&mut self, list: AnyView, cx: &mut Context<Self>) {
        self.workspaces = Some(list);
        cx.notify();
    }

    /// Whether the sidebar has a row for the usage. Without it a wide one has a button.
    pub fn show_usage(&mut self, has_usage: bool, cx: &mut Context<Self>) {
        if self.has_usage != has_usage {
            self.has_usage = has_usage;
            cx.notify();
        }
    }

    /// What scrolls away with the list of workspaces: on a phone the logo, its buttons and the usage,
    /// and nothing in a wide window. It needs the list's full width.
    pub fn top_of_list(cx: &mut Context<Self>) -> AnyView {
        let shell = cx.entity();
        cx.new(|cx| TopOfList {
            _follow: cx.observe(&shell, |_, _, cx| cx.notify()),
            shell: shell.downgrade(),
        })
        .into()
    }

    pub fn toggle_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) {
        if viewport(window).is_compact() {
            let open = self.intent.overlay != Overlay::Sidebar;
            self.cover(open, cx);
        } else {
            self.intent.sidebar_open = !self.intent.sidebar_open;
            self.keep_panels(cx);
            cx.notify();
        }
    }

    /// Slides the sidebar over the main area, or away from it.
    fn cover(&mut self, open: bool, cx: &mut Context<Self>) {
        self.intent.overlay = if open {
            Overlay::Sidebar
        } else {
            Overlay::None
        };
        self.looked_at = (self.clock)(cx);
        // An interrupted finger left it half way.
        self.slide = if self.swipe.take().is_some_and(|swipe| swipe.is_followed()) {
            self.slide.released(open)
        } else {
            self.slide.towards(open)
        };
        cx.notify();
    }

    /// Lets the sidebar follow a finger. Whether the movement was meant for it.
    fn pan(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if event.source != ScrollSource::Touch {
            return false;
        }
        let viewport = viewport(window);
        let now = (self.clock)(cx);
        if event.touch_phase == TouchPhase::Started {
            let opening = !self.slide.is_opening();
            let from_edge = cfg!(target_family = "wasm") && viewport.is_compact();
            let in_reach = !from_edge || f32::from(event.position.x) <= swipe::EDGE;
            // Swipes at the bottom belong to the system.
            let system = viewport.safe_area.bottom;
            let at_bottom = MOBILE_APP
                && system > 0.
                && f32::from(event.position.y) >= viewport.height - system;
            self.swipe = (!opening || in_reach && !at_bottom).then(|| Swipe::new(opening));
            scroller::forget(cx);
        } else if scroller::is_kept(self.scrollers_keep_fingers, cx) {
            self.swipe = None;
        }
        let Some(mut swipe) = self.swipe.take() else {
            return false;
        };
        let by = event.delta.pixel_delta(px(1.)).x.into();
        let width = arrange(&viewport, &self.intent).sidebar.region.width;
        if event.touch_phase != TouchPhase::Started {
            swipe.catch_up(self.slide.place(), width);
        }
        let was_followed = swipe.is_followed();
        match event.touch_phase {
            // What scrolls below the finger hears of it only after this.
            TouchPhase::Started => {
                swipe.start(by, now);
                self.swipe = Some(swipe);
                false
            }
            TouchPhase::Moved => {
                match swipe.step(by, now, self.slide.place(), width) {
                    Step::GiveUp => return false,
                    Step::Wait => {}
                    Step::Follow(place) => {
                        self.slide = self.slide.held(place);
                        cx.notify();
                    }
                }
                let followed = swipe.is_followed();
                self.swipe = Some(swipe);
                followed
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if !was_followed {
                    return false;
                }
                let open = if event.touch_phase == TouchPhase::Ended {
                    if let Step::Follow(place) = swipe.step(by, now, 0., width) {
                        self.slide = self.slide.held(place);
                    }
                    swipe.opens(now)
                } else {
                    self.slide.is_opening()
                };
                self.swipe = Some(swipe);
                self.cover(open, cx);
                window.defer(cx, end_momentum);
                true
            }
        }
    }

    fn window_buttons(&self, window: &Window) -> WindowButtons {
        if window.is_fullscreen() {
            return WindowButtons::Outside;
        }
        self.window_buttons
            .unwrap_or_else(|| WindowButtons::of(window))
    }

    fn arrange(&mut self, window: &Window, cx: &App) -> Layout {
        self.intent.window_buttons_at_left = self.window_buttons(window) == WindowButtons::System;
        let viewport = viewport(window);
        let layout = arrange(&viewport, &self.intent);
        if self.viewport.as_ref().is_some_and(|last| *last != viewport) {
            self.swipe = None;
            self.slide = self.slide.arrived();
        }
        self.viewport = Some(viewport);
        if layout.sidebar.region.placement == Placement::Over {
            let now = (self.clock)(cx);
            if !self.is_held() {
                self.slide = self.slide.after(now.saturating_sub(self.looked_at));
            }
            self.looked_at = now;
            if self.is_held() {
                // It goes nowhere by itself.
            } else if self.slide.is_moving() {
                window.request_animation_frame();
            }
        } else {
            // It does not come back when the window gets narrow again.
            self.intent.overlay = Overlay::None;
            self.slide = Slide::OUT;
            self.swipe = None;
        }
        if !layout.sidebar.resizable {
            self.resize = None;
            self.edge = Edge::Plain;
        }
        layout
    }

    /// Whether a finger moves the sidebar over the main area.
    fn is_held(&self) -> bool {
        self.swipe.as_ref().is_some_and(Swipe::is_followed)
    }

    fn press_edge(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.resize = Some(Resize::Pressed {
            at: event.position.x,
        });
        cx.stop_propagation();
        cx.notify();
    }

    fn move_edge(&mut self, x: Pixels, window: &Window, cx: &mut Context<Self>) {
        let usable_width = viewport(window).usable_width();
        match self.resize {
            Some(Resize::Pressed { at }) if (x - at).abs() > DRAG_THRESHOLD => {
                self.resize = Some(Resize::Moving {
                    from: x,
                    width: sidebar_width(self.intent.sidebar_width, usable_width),
                });
            }
            Some(Resize::Moving { from, width }) => {
                let asked = width + f32::from(x - from);
                self.intent.sidebar_width = sidebar_width(asked, usable_width);
            }
            Some(Resize::Pressed { .. }) | None => return,
        }
        cx.notify();
    }

    fn release_edge(&mut self, cx: &mut Context<Self>) {
        self.resize = None;
        self.keep_panels(cx);
        cx.notify();
    }

    fn keep_panels(&mut self, cx: &App) {
        let Intent {
            sidebar_open,
            sidebar_width,
            ..
        } = self.intent;
        let kept = (self.panels.sidebar_open, self.panels.sidebar_width);
        if kept != (sidebar_open, sidebar_width) {
            self.panels.sidebar_open = sidebar_open;
            self.panels.sidebar_width = sidebar_width;
            self.panels.write(&*Kept::of(cx));
        }
    }

    fn hover_edge(&mut self, hovered: &bool, _: &mut Window, cx: &mut Context<Self>) {
        self.edge = if *hovered {
            let wait = cx.background_executor().timer(HIGHLIGHT_DELAY);
            Edge::Waiting {
                _highlight: cx.spawn(async move |shell, cx| {
                    wait.await;
                    // The window may be gone by then.
                    let _ = shell.update(cx, |shell, cx| {
                        shell.edge = Edge::Highlighted;
                        cx.notify();
                    });
                }),
            }
        } else {
            Edge::Plain
        };
        cx.notify();
    }

    fn press_toggle(cx: &Context<Self>) -> Press {
        Box::new(cx.listener(|shell, _, window, cx| shell.toggle_sidebar(window, cx)))
    }

    fn press_settings(shell: WeakEntity<Self>) -> Press {
        Box::new(move |_, _, cx| {
            // Without the shell nobody can open them.
            let _ = shell.update(cx, |_, cx| cx.emit(Asked::OpenSettings));
        })
    }

    fn press_close(shell: WeakEntity<Self>) -> Press {
        Box::new(move |_, _, cx| {
            // Without the shell there is nothing left to close.
            let _ = shell.update(cx, |shell, cx| shell.cover(false, cx));
        })
    }

    fn docked_sidebar(&self, layout: &Layout, cx: &Context<Self>) -> impl IntoElement {
        let content = sidebar::wide(
            layout,
            self.workspaces.clone(),
            self.has_usage,
            Self::press_toggle(cx),
            Self::press_settings(cx.weak_entity()),
            cx.theme(),
        );
        div()
            .named(names::SIDEBAR)
            .relative()
            .flex_none()
            .w(px(layout.sidebar.region.width))
            .h_full()
            .child(content)
            .when(layout.sidebar.resizable, |sidebar| {
                sidebar.child(self.resize_handle(cx))
            })
    }

    fn resize_handle(&self, cx: &Context<Self>) -> AnyElement {
        let color = cx.theme().colors.foreground;
        let handle = div()
            .named(names::SIDEBAR_RESIZE_HANDLE)
            .absolute()
            .occlude()
            .cursor(CursorStyle::ResizeColumn)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press_edge));
        if self.intent.touch {
            // A finger needs more than a mouse to grab it. In the middle, so that the rows of the list behind it stay in reach.
            return div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(24.))
                .flex()
                .items_center()
                .child(
                    handle
                        .relative()
                        .w_full()
                        .h(px(88.))
                        .flex()
                        .items_center()
                        .justify_end()
                        .pr(px(2.))
                        .child(
                            div()
                                .w(px(4.))
                                .h(px(36.))
                                .rounded(px(2.))
                                .bg(color)
                                .opacity(if self.resize.is_some() { 0.3 } else { 0. }),
                        ),
                )
                .into_any_element();
        }
        let highlighted = matches!(self.edge, Edge::Highlighted) || self.resize.is_some();
        handle
            .top_0()
            .bottom_0()
            // Inside the border.
            .right(px(1.))
            .w(px(5.))
            // The original shows nothing there either.
            .tab_index(0)
            .on_hover(cx.listener(Self::hover_edge))
            .when(highlighted, |handle| {
                handle.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(px(1.))
                        .bg(color)
                        .opacity(0.25),
                )
            })
            .into_any_element()
    }

    /// Follows the pointer wherever it goes while it holds the edge.
    fn follow_pointer(cx: &Context<Self>) -> impl IntoElement {
        let shell = cx.entity();
        canvas(
            |_, _, _| (),
            move |_: Bounds<Pixels>, (), window, _| {
                let moving = shell.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        moving.update(cx, |shell, cx| {
                            shell.move_edge(event.position.x, window, cx);
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        shell.update(cx, |shell, cx| shell.release_edge(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// Sees a finger before anything else does, as long as it is the first child.
    fn follow_finger(cx: &Context<Self>) -> impl IntoElement {
        let shell = cx.entity();
        canvas(
            |_, _, _| (),
            move |_: Bounds<Pixels>, (), window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase.capture() && shell.update(cx, |shell, cx| shell.pan(event, window, cx))
                    {
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// The sidebar over the main area, or on its way.
    fn covering_sidebar(
        &self,
        layout: &Layout,
        buttons: WindowButtons,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let place = self.slide.place();
        let width = layout.sidebar.region.width;
        let theme = cx.theme();
        let content = if layout.compact {
            let above = match buttons {
                WindowButtons::System => WINDOW_BUTTONS_HEIGHT,
                WindowButtons::Drawn => window_buttons::HEIGHT,
                WindowButtons::Outside => 0.,
            };
            sidebar::compact(
                layout,
                self.workspaces.clone(),
                above,
                || {
                    let close = Self::press_close(cx.weak_entity());
                    sidebar::top_of_list(layout, self.has_usage, !self.intent.touch, close, theme)
                },
                Self::press_settings(cx.weak_entity()),
                theme,
            )
        } else {
            sidebar::wide(
                layout,
                self.workspaces.clone(),
                self.has_usage,
                Self::press_toggle(cx),
                Self::press_settings(cx.weak_entity()),
                theme,
            )
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .child(
                div()
                    .named(names::SIDEBAR_BACKDROP)
                    .absolute()
                    .size_full()
                    .bg(gpui::black().opacity(0.5 * place))
                    .on_click(Self::press_close(cx.weak_entity())),
            )
            .child(
                div()
                    .named(names::SIDEBAR)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px((place - 1.) * width))
                    .w(px(width))
                    .occlude()
                    .child(content),
            )
    }

    /// The top of the main area. The screens will put their titles and buttons into it.
    fn header(
        &self,
        layout: &Layout,
        buttons: WindowButtons,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let insets = layout.center.region.insets;
        let compact = layout.center.header == Header::Compact;
        let docked = layout.sidebar.region.placement == Placement::Docked;
        let (left, right) = match buttons {
            WindowButtons::System if layout.center_corners.left => (WINDOW_BUTTONS_WIDTH, 0.),
            WindowButtons::Drawn if layout.center_corners.right => (0., window_buttons::ALL),
            _ => (0., 0.),
        };
        let toggle = if layout.compact {
            let open = layout.overlay == Overlay::Sidebar;
            Some(sidebar::compact_toggle(open, Self::press_toggle(cx), theme).into_any_element())
        } else if layout.toggle_owner == ToggleOwner::Content && !docked {
            let open = self.intent.sidebar_open;
            Some(
                sidebar::toggle(
                    open,
                    false,
                    layout.sizing,
                    Side::Right,
                    Self::press_toggle(cx),
                    theme,
                )
                .ml(px(-8.))
                .into_any_element(),
            )
        } else {
            None
        };
        let line = div()
            .h_full()
            .flex()
            .items_center()
            .gap_2()
            .children(toggle)
            .children(
                self.screen
                    .as_ref()
                    .and_then(|screen| screen.header.clone())
                    .map(|header| div().flex_1().min_w_0().h_full().child(header)),
            );
        // A wide window without a header keeps its place.
        let has_line = self.screen.as_ref().is_some_and(|own| own.header.is_some());
        div().child(
            moves_window(div())
                .named(names::HEADER)
                .w_full()
                .when(!compact, gpui::Styled::border_b_1)
                .when(has_line, |header| header.border_color(theme.colors.border))
                .h(px(layout.center.header_height))
                .pt(px(insets.top + if compact { 8. } else { 0. }))
                .pl(px(insets.left + left + 12.))
                .pr(px(insets.right + right + 12.))
                .child(line),
        )
    }

    /// Next to the window's own buttons, where it stays while the sidebar opens and closes.
    fn window_toggle(&self, layout: &Layout, cx: &Context<Self>) -> Div {
        let open = self.intent.sidebar_open;
        div()
            .absolute()
            .top(px(1.))
            .left(px(WINDOW_BUTTONS_WIDTH + 12.))
            .h(px(36.))
            .flex()
            .items_center()
            .border_b_1()
            .child(
                sidebar::toggle(
                    open,
                    true,
                    layout.sizing,
                    Side::Right,
                    Self::press_toggle(cx),
                    cx.theme(),
                )
                .ml(px(-8.)),
            )
    }
}

/// GPUI lets a fast finger scroll on after it lifted, and until that is over it takes the next tap
/// for a stop. There is nothing left to scroll after a swipe, so a finger beside the window stops
/// it.
pub(crate) fn end_momentum(window: &mut Window, cx: &mut App) {
    for phase in [TouchPhase::Started, TouchPhase::Cancelled] {
        let finger = TouchEvent {
            id: TouchId(u64::MAX),
            phase,
            position: point(px(-1.), px(-1.)),
            ..TouchEvent::default()
        };
        window.dispatch_event(PlatformInput::Touch(finger), cx);
    }
}

struct TopOfList {
    shell: WeakEntity<Shell>,
    _follow: Subscription,
}

impl Render for TopOfList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = self.shell.upgrade();
        let known = shell.map(|shell| {
            let shell = shell.read(cx);
            (shell.intent.clone(), shell.has_usage)
        });
        let (intent, has_usage) = known.unwrap_or_default();
        let layout = arrange(&viewport(window), &intent);
        div().w_full().flex_none().when(layout.compact, |top| {
            let close = Shell::press_close(self.shell.clone());
            top.child(sidebar::top_of_list(
                &layout,
                has_usage,
                !intent.touch,
                close,
                cx.theme(),
            ))
        })
    }
}

/// How much of the end of the list of workspaces lies below the buttons that float over it.
pub fn covered_end_of_list(window: &Window) -> Pixels {
    let viewport = viewport(window);
    if viewport.is_compact() {
        px(sidebar::FLOATING_BAR_HEIGHT + viewport.safe_area.bottom)
    } else {
        px(0.)
    }
}

pub(crate) fn viewport(window: &Window) -> Viewport {
    let size = window.viewport_size();
    let safe_area = window.insets().safe_area;
    Viewport {
        safe_area: Insets {
            top: safe_area.top.into(),
            right: safe_area.right.into(),
            bottom: safe_area.bottom.into(),
            left: safe_area.left.into(),
        },
        ..Viewport::new(size.width.into(), size.height.into())
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = self.arrange(window, cx);
        let buttons = self.window_buttons(window);
        let drawn = buttons == WindowButtons::Drawn;
        // A window that fills the screen has no edge to grab.
        let has_grips = drawn && !window.is_maximized();
        let theme = cx.theme();
        let root = div()
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(theme.colors.surface0)
            .text_color(theme.colors.foreground)
            .font_family(font::interface(cx))
            .text_size(theme.font_sizes.base)
            .child(follow_mouse());
        let sheet = self.sheet.as_ref().map(|sheet| sheet.view.clone());
        let toasts =
            toast::place(&viewport(window), &layout, self.has_tabs).child(self.toasts.clone());
        let window_buttons = drawn.then(|| window_buttons::draw(window, theme));
        let grips = has_grips.then(window_buttons::grips).into_iter().flatten();
        let front = match self.stage {
            Stage::Starting => Some(splash(theme).into_any_element()),
            Stage::Welcome | Stage::Started if self.front.is_some() => {
                self.front.clone().map(gpui::IntoElement::into_any_element)
            }
            Stage::Welcome => {
                let bottom = viewport(window).safe_area.bottom;
                let on_direct = cx.listener(|_, _, _, cx| cx.emit(Asked::DirectConnection));
                let on_settings = cx.listener(|_, _, _, cx| cx.emit(Asked::OpenSettings));
                let (on_direct, on_settings) = (Box::new(on_direct), Box::new(on_settings));
                let start = welcome(on_direct, on_settings, layout.sizing, bottom, window, cx);
                Some(start.into_any_element())
            }
            Stage::Started => None,
        };
        if let Some(front) = front {
            return root
                .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
                .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
                .on_action(cx.listener(|_, _: &ToggleSettings, _, cx| {
                    cx.emit(Asked::ToggleSettings);
                }))
                .child(front)
                .children(sheet)
                .child(toasts)
                .children(window_buttons)
                .children(grips)
                .into_any_element();
        }
        let docked = layout.sidebar.region.placement == Placement::Docked;
        // A finger on a sheet moves that.
        let can_swipe = self.sheet.is_none() && layout.sidebar.region.placement == Placement::Over;
        let covering = !docked && self.slide != Slide::OUT && self.slide.place() > 0.
            || self.slide.is_moving();
        root.on_action(cx.listener(|shell, _: &ToggleSidebar, window, cx| {
            shell.toggle_sidebar(window, cx);
        }))
        .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
        .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
        .on_action(cx.listener(|_, _: &ToggleSettings, _, cx| cx.emit(Asked::ToggleSettings)))
        .when(can_swipe, |root| root.child(Self::follow_finger(cx)))
        .child(
            div()
                .named(if layout.compact {
                    names::COMPACT_SHELL
                } else {
                    names::WIDE_SHELL
                })
                .size_full()
                .flex()
                .when(docked, |row| row.child(self.docked_sidebar(&layout, cx)))
                .when_some(layout.spine, |row, spine| {
                    row.child(div().flex_none().w(px(spine.gap)))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(self.header(&layout, buttons, cx))
                        .children(self.screen.as_ref().map(|screen| {
                            div()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .child(screen.body.clone())
                        })),
                ),
        )
        .when(covering, |root| {
            root.child(self.covering_sidebar(&layout, buttons, cx))
        })
        .when(layout.toggle_owner == ToggleOwner::Window, |root| {
            root.child(self.window_toggle(&layout, cx))
        })
        .when(self.resize.is_some(), |root| {
            root.cursor(CursorStyle::ResizeColumn)
                .child(Self::follow_pointer(cx))
        })
        .children(sheet)
        .child(toasts)
        .children(window_buttons)
        .children(grips)
        .into_any_element()
    }
}
