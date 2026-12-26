//! What fills a window: the sidebar and the explorer beside or over the main area.

mod explorer;
mod focus_mode;
mod shortcuts;

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Bounds, Context, CursorStyle, Div, Entity, EventEmitter, FocusHandle,
    IntoElement, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, ScrollEvent, ScrollSource, Subscription, Task, TouchEvent, TouchId, TouchPhase,
    WeakEntity, Window, actions, canvas, div, point, px,
};

pub use paseo_content::links::SettingsPage;

use crate::activity::{self, Active};
use crate::content;
use crate::control::Press;
use crate::device::Device;
use crate::download::{self, Downloads};
use crate::floating::Side;
use crate::font;
use crate::grab::{follow_mouse, moves_window};
use crate::layout::{
    Header, Insets, Intent, Layout, Overlay, Placement, Sizing, ToggleOwner, Viewport, arrange,
    explorer_width, sidebar_width,
};
use crate::names::{self, Name, Named};
use crate::overlay;
use crate::pointer::Pointer;
use crate::question;
use crate::quitting::quitting;
use crate::scroller;
use crate::sheet::{self, Filling, Form, Gone};
use crate::shortcuts as keys;
pub use crate::sidebar::Menus;
use crate::sidebar::{self, Contents, Presses, UsageRow};
use crate::slide::Slide;
use crate::startup::splash;
use crate::storage::{Kept, Panels};
use crate::swipe::{self, Step, Swipe};
use crate::system_view::{covers, shades};
use crate::theme::{self, ActiveTheme, Preference};
use crate::toast::{self, Toasts};
use crate::welcome::welcome;
use crate::window_buttons::{self, WindowButtons};
pub use explorer::{Explorer, ExplorerMoved};
pub use focus_mode::{FocusModeSet, buttons_beside_tabs};

actions!(shell, [FocusNext, FocusPrevious]);

/// Sets up what every window needs.
pub fn init(preference: Preference, device: Device, cx: &mut App) {
    let keyboard = device.keyboard;
    cx.set_global(keyboard);
    cx.set_global(device.pointer);
    cx.set_global(Kept(device.storage));
    keys::init(cx);
    font::init(cx);
    sheet::init(cx);
    theme::init(preference, cx);
    question::init(cx);
    toast::init(cx);
    download::init(cx);
    content::init(keyboard, cx);
    cx.bind_keys([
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
    /// At the end of that line, where there is room for it.
    pub actions: Option<AnyView>,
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
    /// Why the daemon did not start, as long as that is the stage.
    failed_start: Option<AnyView>,
    is_quitting: bool,
    screen: Option<Screen>,
    /// In place of the sidebar and the main area.
    front: Option<AnyView>,
    /// A finger can pull the sidebar over it.
    is_front_at_start: bool,
    workspaces: Option<AnyView>,
    explorer: Option<Explorer>,
    /// From the one behind all others to the one in front.
    sheets: Vec<OpenSheet>,
    /// The list of the shortcuts, if it is open.
    dialog: WeakEntity<keys::ShortcutsDialog>,
    /// Each covers all else while it has something to show.
    over: Vec<AnyView>,
    toasts: Entity<Toasts>,
    downloads: Entity<Downloads>,
    /// Below the header there is a row of tabs.
    has_tabs: bool,
    /// It can have the whole window.
    has_workspace: bool,
    /// At the end of the line at the top of a phone, for a screen without a header.
    on_phones: Option<AnyView>,
    has_usage: bool,
    usage: Option<AnyView>,
    callout: Option<AnyView>,
    menus: Menus,
    /// The screen needs the place of the header.
    is_header_hidden: bool,
    is_display_open: bool,
    /// None to ask the window.
    window_buttons: Option<WindowButtons>,
    scrollers_keep_fingers: bool,
    intent: Intent,
    /// As they were last kept.
    panels: Panels,
    slide: Slide,
    /// When `slide` was last looked at.
    looked_at: Duration,
    /// What the finger may still mean, and only one of them once something follows it.
    swipes: Vec<Swipe>,
    /// The window as it was last drawn.
    viewport: Option<Viewport>,
    /// The time since the window opened.
    clock: Box<dyn Fn(&App) -> Duration>,
    resize: Option<(Dragged, Resize)>,
    sidebar_edge: Edge,
    explorer_edge: Edge,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

struct OpenSheet {
    view: AnyView,
    focus: FocusHandle,
    stays_behind: bool,
    _gone: Subscription,
}

/// What the user wants, and the shell can't do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// To type where a daemon is.
    DirectConnection,
    /// To paste a link that pairs the app with a daemon.
    RemoteSsh,
    PairingLink,
    AddProject,
    /// Not in a certain project.
    NewWorkspace,
    /// Of the list of workspaces, on a phone.
    DisplayPreferences,
    OpenSettings,
    /// The page about them in the settings.
    AgentProfiles,
    /// The page about the profiles for terminals.
    TerminalProfiles,
    /// The page about the daemon of the open workspace.
    DaemonSettings,
    /// By the key, which also leaves them.
    ToggleSettings,
    /// The report about the app.
    Diagnostics,
    /// What accounts have used.
    Usage,
}

/// The user wants the settings of the provider with this ID, over what is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderWanted(pub String);

/// A link leads to this page of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsWanted(pub SettingsPage);

/// The user wants the settings of a project, by the IDs of its host and of the project there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSettingsWanted {
    pub host: String,
    pub project: String,
}

/// The user wants another window, with the project in this folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowWanted(pub String);

/// What the user wants to do about a host whose daemon refuses the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AboutRefusal {
    /// To see why, in the sheet where another password can be given.
    Show,
    Retry,
}

/// With the ID of the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusalWanted {
    pub host: String,
    pub wish: AboutRefusal,
}

impl EventEmitter<Active> for Shell {}
impl EventEmitter<Asked> for Shell {}
impl EventEmitter<RefusalWanted> for Shell {}
impl EventEmitter<ProjectSettingsWanted> for Shell {}
impl EventEmitter<WindowWanted> for Shell {}
impl EventEmitter<SettingsWanted> for Shell {}
impl EventEmitter<ProviderWanted> for Shell {}
impl EventEmitter<ExplorerMoved> for Shell {}

/// How far the start got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Starting,
    /// The app's own daemon did not start.
    Failed,
    /// There is no daemon to show.
    Welcome,
    Started,
}

/// Whose edge the user moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dragged {
    Sidebar,
    Explorer,
}

/// Somebody holds an edge.
#[derive(Debug, Clone, Copy)]
enum Resize {
    Pressed { at: Pixels },
    Moving { from: Pixels, width: f32 },
}

/// Whether an edge shows that it can be moved.
enum Edge {
    Plain,
    Waiting { _highlight: Task<()> },
    Highlighted,
}

impl Edge {
    const fn is_highlighted(&self) -> bool {
        matches!(self, Self::Highlighted)
    }
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(all(feature = "measure", not(target_family = "wasm")))]
        crate::measure::listen(window, cx);
        let opened = cx.background_executor().now();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        keys::answer(&cx.entity(), window, cx);
        // Paseo's app for tablets starts without the sidebar.
        let panels = Panels::read(&*Kept::of(cx), !MOBILE_APP);
        Self {
            stage: Stage::Starting,
            failed_start: None,
            is_quitting: false,
            screen: None,
            front: None,
            is_front_at_start: false,
            workspaces: None,
            explorer: None,
            sheets: vec![],
            dialog: WeakEntity::new_invalid(),
            over: vec![],
            toasts: Toasts::of_app(cx),
            downloads: Downloads::of(cx),
            has_tabs: false,
            has_workspace: false,
            on_phones: None,
            has_usage: true,
            usage: None,
            callout: None,
            menus: Menus::default(),
            is_header_hidden: false,
            is_display_open: false,
            window_buttons: None,
            scrollers_keep_fingers: MOBILE_APP,
            intent: Intent {
                sidebar_open: panels.sidebar_open,
                sidebar_width: panels.sidebar_width,
                touch: Pointer::of(cx).is_finger(),
                ..Intent::default()
            },
            panels,
            slide: Slide::at(Overlay::None),
            looked_at: Duration::ZERO,
            swipes: Vec::new(),
            viewport: None,
            clock: Box::new(move |cx| cx.background_executor().now() - opened),
            resize: None,
            sidebar_edge: Edge::Plain,
            explorer_edge: Edge::Plain,
            focus,
            _subscriptions: [
                cx.observe_window_appearance(window, |_, window, cx| {
                    theme::follow_system(window, cx);
                }),
                // No finger is left half way, also not in the picture of the app that iOS keeps.
                cx.observe_window_activation(window, |shell, window, cx| {
                    if !window.is_window_active() {
                        keys::lose_keys(cx);
                    }
                    if !window.is_window_active() && !shell.swipes.is_empty() {
                        shell.swipes.clear();
                        shell.slide = shell.slide.arrived();
                        cx.notify();
                    }
                }),
                // Otherwise no key would reach the shell after a pressed button went away.
                cx.on_focus_lost(window, |shell, window, cx| {
                    let sheet = shell.sheets.last().map(|sheet| &sheet.focus);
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
        self.failed_start = None;
        cx.notify();
    }

    /// Replaces the logo with the ways to connect, as long as there is no daemon to show.
    pub fn welcome(&mut self, cx: &mut Context<Self>) {
        if self.stage == Stage::Starting {
            self.stage = Stage::Welcome;
            cx.notify();
        }
    }

    /// Replaces the logo with what says why the app's own daemon did not start. The screens stay if
    /// they are there already.
    pub fn fail_start(&mut self, why: AnyView, cx: &mut Context<Self>) {
        if self.stage != Stage::Started {
            self.stage = Stage::Failed;
            self.failed_start = Some(why);
            cx.notify();
        }
    }

    /// Shows the logo again after [`Self::fail_start`].
    pub fn start_again(&mut self, cx: &mut Context<Self>) {
        if self.stage == Stage::Failed {
            self.stage = Stage::Starting;
            self.failed_start = None;
            cx.notify();
        }
    }

    /// Covers everything until the app is gone, because it still waits for its daemon to end.
    pub fn quit(&mut self, cx: &mut Context<Self>) {
        self.is_quitting = true;
        cx.notify();
    }

    /// Shows the ways to connect again, because the app knows no daemon any more.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Welcome;
        self.failed_start = None;
        self.screen = None;
        self.workspaces = None;
        cx.notify();
    }

    /// Fills the main area, in place of what was there.
    pub fn show(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.screen = Some(screen);
        cx.notify();
    }

    /// Gives the place of the header to the screen, also what the system covers of it.
    pub fn hide_header(&mut self, is_hidden: bool, cx: &mut Context<Self>) {
        if self.is_header_hidden != is_hidden {
            self.is_header_hidden = is_hidden;
            cx.notify();
        }
    }

    /// Tells whether the screen starts with a row of tabs, which short messages leave free.
    pub fn show_tabs(&mut self, has_tabs: bool, cx: &mut Context<Self>) {
        if self.has_tabs != has_tabs {
            self.has_tabs = has_tabs;
            cx.notify();
        }
    }

    /// Puts something at the end of the line at the top, in a window as narrow as a phone. A screen
    /// with a header has its own things there.
    pub fn show_on_phones(&mut self, view: Option<AnyView>, cx: &mut Context<Self>) {
        self.on_phones = view;
        cx.notify();
    }

    /// Fills the window, in place of the sidebar and the main area, until [`Self::leave_front`]. On
    /// a phone the sidebar can still come over it, and goes away as it opens.
    /// It has to keep clear of what [`Self::room`] says.
    pub fn show_in_front(&mut self, view: AnyView, window: &mut Window, cx: &mut Context<Self>) {
        self.front = Some(view);
        overlay::cover(cx);
        // Whatever had it can't be seen any more.
        window.focus(&self.focus, cx);
        self.is_front_at_start = false;
        self.swipes.clear();
        self.uncover(cx);
        cx.notify();
    }

    /// Whether a finger can pull the sidebar over what is in front, as on the first page there.
    pub fn set_front_at_start(&mut self, is_at_start: bool, cx: &mut Context<Self>) {
        if self.is_front_at_start != is_at_start {
            self.is_front_at_start = is_at_start;
            cx.notify();
        }
    }

    /// On a phone, slides the list of workspaces over what is in front. Before there is a list, what
    /// is in front goes.
    pub fn go_to_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stage == Stage::Started {
            self.cover(Overlay::Sidebar, cx);
        } else {
            self.leave_front(window, cx);
        }
    }

    /// Shows the sidebar and the main area again, as they were.
    pub fn leave_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.front.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// Tells whether the menu that [`Asked::DisplayPreferences`] asks for is open, which its button shows
    /// on a phone.
    pub fn show_display_open(&mut self, is_open: bool, cx: &mut Context<Self>) {
        if self.is_display_open != is_open {
            self.is_display_open = is_open;
            cx.notify();
        }
    }

    pub const fn has_front(&self) -> bool {
        self.front.is_some()
    }

    /// Whether the sidebar or the explorer lies over the main area, or is on its way there.
    pub fn is_covered(&self) -> bool {
        self.slide.goal() != Overlay::None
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

    pub const fn is_display_open(&self) -> bool {
        self.is_display_open
    }

    /// Shows something over everything else, until the user or `filling` itself is done with it.
    pub fn open_sheet<F: Filling>(
        &mut self,
        name: Name,
        filling: Entity<F>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sheets.pop_if(|sheet| !sheet.stays_behind);
        self.open_sheet_over(name, filling, window, cx);
    }

    /// The same, for one that the user did not ask for. What is open stays behind it.
    pub fn open_sheet_over<F: Filling>(
        &mut self,
        name: Name,
        filling: Entity<F>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sheet = cx.new(|cx| Form::new(name, filling, window, cx));
        self.sheets.push(OpenSheet {
            focus: sheet.read(cx).focus().clone(),
            _gone: cx.subscribe(&sheet, |shell, sheet, Gone, cx| {
                let id = sheet.entity_id();
                shell.sheets.retain(|sheet| sheet.view.entity_id() != id);
                cx.notify();
            }),
            stays_behind: F::STAYS_BEHIND,
            view: sheet.into(),
        });
        // A finger that holds the sidebar has something else below it now.
        self.swipes.clear();
        cx.notify();
    }

    /// Puts something over everything that covers the window by itself while it has something to show,
    /// such as the list for switching between workspaces.
    pub fn cover_with(&mut self, view: AnyView, cx: &mut Context<Self>) {
        self.over.push(view);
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

    /// Draws that row, which emits what a press asks for by itself.
    pub fn draw_usage(&mut self, row: AnyView, cx: &mut Context<Self>) {
        self.usage = Some(row);
        cx.notify();
    }

    fn usage_row(&self) -> UsageRow {
        match &self.usage {
            _ if !self.has_usage => UsageRow::Hidden,
            Some(row) => UsageRow::Drawn(row.clone()),
            None => UsageRow::Plain,
        }
    }

    /// Puts this between the list and the footer of a wide sidebar.
    pub fn show_callout(&mut self, callout: AnyView, cx: &mut Context<Self>) {
        self.callout = Some(callout);
        cx.notify();
    }

    /// Puts the menus into the sidebar.
    pub fn show_menus(&mut self, menus: Menus, cx: &mut Context<Self>) {
        self.menus = menus;
        cx.notify();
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
        let open = !self.is_sidebar_open(window);
        if viewport(window).is_compact() {
            self.cover(
                if open {
                    Overlay::Sidebar
                } else {
                    Overlay::None
                },
                cx,
            );
        } else {
            self.intent.sidebar_open = open;
            self.keep_panels(cx);
            cx.notify();
        }
    }

    /// On a phone, goes from what is over the main area to what lies below it.
    pub fn uncover(&mut self, cx: &mut Context<Self>) {
        if self.intent.overlay != Overlay::None {
            self.cover(Overlay::None, cx);
        }
    }

    pub fn is_sidebar_open(&self, window: &Window) -> bool {
        if viewport(window).is_compact() {
            self.intent.overlay == Overlay::Sidebar
        } else {
            self.intent.sidebar_open
        }
    }

    /// Closes the sidebar and the explorer if one of them is open, and otherwise opens both.
    fn toggle_sidebars(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.explorer.is_none() {
            self.toggle_sidebar(window, cx);
            return;
        }
        let (sidebar, explorer) = (self.is_sidebar_open(window), self.is_explorer_open(window));
        let open = !sidebar && !explorer;
        if sidebar != open {
            self.toggle_sidebar(window, cx);
        }
        if explorer != open {
            self.toggle_explorer(window, cx);
        }
    }

    /// Slides the sidebar or the explorer over the main area, or what is there away from it.
    fn cover(&mut self, overlay: Overlay, cx: &mut Context<Self>) {
        if self.intent.overlay != overlay
            && [self.intent.overlay, overlay].contains(&Overlay::Explorer)
        {
            cx.emit(ExplorerMoved::Over(overlay == Overlay::Explorer));
        }
        self.intent.overlay = overlay;
        self.looked_at = (self.clock)(cx);
        // An interrupted finger left it half way.
        self.slide = if self.is_held() {
            self.slide.released(overlay)
        } else {
            self.slide.towards(overlay)
        };
        self.swipes.clear();
        cx.notify();
    }

    /// What a finger that comes down there may move.
    fn swipes_from(&self, event: &ScrollEvent, viewport: &Viewport, layout: &Layout) -> Vec<Swipe> {
        let over = self.slide.goal();
        if over != Overlay::None {
            return vec![Swipe::closing(over)];
        }
        // Swipes at the bottom belong to the system.
        let system = viewport.safe_area.bottom;
        let y = f32::from(event.position.y);
        if MOBILE_APP && system > 0. && y >= viewport.height - system {
            return Vec::new();
        }
        let from_edge = cfg!(target_family = "wasm") && viewport.is_compact();
        let x = f32::from(event.position.x);
        let mut swipes = Vec::new();
        if layout.sidebar.region.placement == Placement::Over && (!from_edge || x <= swipe::EDGE) {
            swipes.push(Swipe::opening(Overlay::Sidebar));
        }
        let can_explore = self.front.is_none()
            && self.explorer.is_some()
            && layout.explorer.region.placement == Placement::Over;
        if can_explore && (!from_edge || x >= viewport.width - swipe::EDGE) {
            swipes.push(Swipe::opening(Overlay::Explorer));
        }
        swipes
    }

    /// Lets the sidebar or the explorer follow a finger. Whether the movement was meant for them.
    fn pan(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if event.source != ScrollSource::Touch {
            return false;
        }
        let viewport = viewport(window);
        let now = (self.clock)(cx);
        let layout = arrange(&viewport, &self.intent);
        let width = |over| match over {
            Overlay::Explorer => layout.explorer.region.width,
            Overlay::Sidebar | Overlay::None => layout.sidebar.region.width,
        };
        let by = event.delta.pixel_delta(px(1.)).x.into();
        if event.touch_phase == TouchPhase::Started {
            self.swipes = self.swipes_from(event, &viewport, &layout);
            scroller::forget(cx);
            // What scrolls below the finger hears of it only after this.
            for swipe in &mut self.swipes {
                swipe.start(by, now);
            }
            return false;
        }
        if scroller::is_kept(self.scrollers_keep_fingers, cx) {
            self.swipes.clear();
        }
        let slide = self.slide;
        for swipe in &mut self.swipes {
            swipe.catch_up(slide.how_far(swipe.over()), width(swipe.over()));
        }
        if event.touch_phase == TouchPhase::Moved {
            let mut followed = None;
            self.swipes.retain_mut(|swipe| {
                let over = swipe.over();
                match swipe.step(by, now, slide.how_far(over), width(over)) {
                    Step::GiveUp => false,
                    Step::Wait => true,
                    // The other one is still on its way out.
                    Step::Follow(_) if slide.is_beyond(over) => false,
                    Step::Follow(place) => {
                        followed = Some((over, place));
                        true
                    }
                }
            });
            let Some((over, place)) = followed else {
                return false;
            };
            self.swipes.retain(Swipe::is_followed);
            self.slide = self.slide.held(over, place);
            cx.notify();
            return true;
        }
        self.swipes.retain(Swipe::is_followed);
        let Some(swipe) = self.swipes.first_mut() else {
            return false;
        };
        let over = swipe.over();
        let goal = if event.touch_phase == TouchPhase::Ended {
            if let Step::Follow(place) = swipe.step(by, now, 0., width(over)) {
                self.slide = self.slide.held(over, place);
            }
            if swipe.opens(now) {
                over
            } else {
                Overlay::None
            }
        } else {
            self.slide.goal()
        };
        self.cover(goal, cx);
        window.defer(cx, end_momentum);
        true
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
            self.swipes.clear();
            self.slide = self.slide.arrived();
        }
        self.viewport = Some(viewport);
        if layout.overlay != self.intent.overlay {
            // It does not come back when the window gets narrow again.
            self.intent.overlay = layout.overlay;
            self.slide = Slide::at(layout.overlay);
            self.swipes.clear();
        }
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
            self.slide = Slide::at(Overlay::None);
            self.swipes.clear();
        }
        if !layout.sidebar.resizable {
            if self.is_dragged(Dragged::Sidebar) {
                self.resize = None;
            }
            self.sidebar_edge = Edge::Plain;
        }
        if layout.explorer.region.placement != Placement::Docked {
            if self.is_dragged(Dragged::Explorer) {
                self.resize = None;
            }
            self.explorer_edge = Edge::Plain;
        }
        layout
    }

    /// Whether something follows a finger over the main area.
    fn is_held(&self) -> bool {
        self.swipes.iter().any(Swipe::is_followed)
    }

    fn is_dragged(&self, edge: Dragged) -> bool {
        self.resize.as_ref().is_some_and(|(held, _)| *held == edge)
    }

    fn press_edge(&mut self, edge: Dragged, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let at = event.position.x;
        self.resize = Some((edge, Resize::Pressed { at }));
        cx.stop_propagation();
        cx.notify();
    }

    fn move_edge(&mut self, x: Pixels, window: &Window, cx: &mut Context<Self>) {
        let Some((edge, resize)) = self.resize else {
            return;
        };
        let viewport = viewport(window);
        let layout = arrange(&viewport, &self.intent);
        // Whether the first points count is as in Paseo.
        let (threshold, width) = match edge {
            Dragged::Sidebar => (DRAG_THRESHOLD, layout.sidebar.region.width),
            Dragged::Explorer if self.intent.touch => {
                (DRAG_THRESHOLD, layout.explorer.region.width)
            }
            Dragged::Explorer => (px(0.), layout.explorer.region.width),
        };
        let resize = match resize {
            Resize::Pressed { at } if (x - at).abs() <= threshold => return,
            Resize::Pressed { at } => Resize::Moving {
                from: if edge == Dragged::Explorer && !MOBILE_APP {
                    at
                } else {
                    x
                },
                width,
            },
            moving @ Resize::Moving { .. } => moving,
        };
        self.resize = Some((edge, resize));
        if let Resize::Moving { from, width } = resize {
            let by = f32::from(x - from);
            match edge {
                Dragged::Sidebar => {
                    let usable_width = viewport.usable_width();
                    self.intent.sidebar_width = sidebar_width(width + by, usable_width);
                }
                Dragged::Explorer => {
                    let own = &layout.explorer;
                    let width = explorer_width(width - by, own.row_width, own.min_width);
                    self.intent.explorer_width = width;
                }
            }
        }
        cx.notify();
    }

    fn release_edge(&mut self, cx: &mut Context<Self>) {
        match self.resize.take() {
            Some((Dragged::Sidebar, _)) => self.keep_panels(cx),
            Some((Dragged::Explorer, Resize::Moving { .. })) => {
                cx.emit(ExplorerMoved::Width(self.intent.explorer_width));
            }
            Some((Dragged::Explorer, Resize::Pressed { .. })) | None => {}
        }
        cx.notify();
    }

    fn keep_panels(&mut self, cx: &App) {
        let Intent {
            sidebar_open,
            sidebar_width,
            ..
        } = self.intent;
        let now = Panels {
            sidebar_open,
            sidebar_width,
            ..self.panels
        };
        self.keep(now, cx);
    }

    fn keep(&mut self, now: Panels, cx: &App) {
        if self.panels != now {
            self.panels = now;
            self.panels.write(&*Kept::of(cx));
        }
    }

    fn edge_mut(&mut self, edge: Dragged) -> &mut Edge {
        match edge {
            Dragged::Sidebar => &mut self.sidebar_edge,
            Dragged::Explorer => &mut self.explorer_edge,
        }
    }

    fn hover_edge(&mut self, edge: Dragged, hovered: bool, cx: &mut Context<Self>) {
        let delay = match edge {
            Dragged::Sidebar => HIGHLIGHT_DELAY,
            Dragged::Explorer => explorer::HIGHLIGHT_DELAY,
        };
        *self.edge_mut(edge) = if hovered {
            let wait = cx.background_executor().timer(delay);
            Edge::Waiting {
                _highlight: cx.spawn(async move |shell, cx| {
                    wait.await;
                    // The window may be gone by then.
                    let _ = shell.update(cx, |shell, cx| {
                        *shell.edge_mut(edge) = Edge::Highlighted;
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

    fn press(asked: Asked, cx: &Context<Self>) -> Press {
        let shell = cx.weak_entity();
        Box::new(move |_, _, cx| {
            // Without the shell nobody can do it.
            let _ = shell.update(cx, |_, cx| cx.emit(asked));
        })
    }

    fn press_close(shell: WeakEntity<Self>) -> Press {
        Box::new(move |_, _, cx| {
            // Without the shell there is nothing left to close.
            let _ = shell.update(cx, |shell, cx| shell.cover(Overlay::None, cx));
        })
    }

    fn sidebar_presses(cx: &Context<Self>) -> Presses {
        Presses {
            new_workspace: Self::press(Asked::NewWorkspace, cx),
            settings: Self::press(Asked::OpenSettings, cx),
            usage: Self::press(Asked::Usage, cx),
        }
    }

    fn press_display(shell: WeakEntity<Self>) -> Press {
        Box::new(move |_, _, cx| {
            // Without the shell nobody could hear it.
            let _ = shell.update(cx, |_, cx| cx.emit(Asked::DisplayPreferences));
        })
    }

    fn contents(&self) -> Contents<'_> {
        Contents {
            list: self.workspaces.clone(),
            callout: self.callout.clone(),
            menus: &self.menus,
            usage: self.usage_row(),
        }
    }

    fn docked_sidebar(&self, layout: &Layout, cx: &Context<Self>) -> impl IntoElement {
        let content = sidebar::wide(
            layout,
            self.contents(),
            Self::press_toggle(cx),
            Self::sidebar_presses(cx),
            cx,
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
        let held = self.is_dragged(Dragged::Sidebar);
        let handle = div()
            .named(names::SIDEBAR_RESIZE_HANDLE)
            .absolute()
            .occlude()
            .cursor(CursorStyle::ResizeColumn)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, event, _, cx| shell.press_edge(Dragged::Sidebar, event, cx)),
            );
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
                                .opacity(if held { 0.3 } else { 0. }),
                        ),
                )
                .into_any_element();
        }
        let highlighted = held || self.sidebar_edge.is_highlighted();
        handle
            .top_0()
            .bottom_0()
            // Inside the border.
            .right(px(1.))
            .w(px(5.))
            // The original shows nothing there either.
            .tab_index(0)
            .on_hover(cx.listener(|shell, hovered, _, cx| {
                shell.hover_edge(Dragged::Sidebar, *hovered, cx);
            }))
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
        let place = self.slide.how_far(Overlay::Sidebar);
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
                &self.menus,
                above,
                || {
                    let close = Self::press_close(cx.weak_entity());
                    sidebar::top_of_list(
                        layout,
                        (self.usage_row(), Self::press(Asked::Usage, cx)),
                        !self.intent.touch,
                        close,
                        Self::press_display(cx.weak_entity()),
                        self.is_display_open,
                        theme,
                    )
                },
                Self::sidebar_presses(cx),
                cx,
            )
        } else {
            sidebar::wide(
                layout,
                self.contents(),
                Self::press_toggle(cx),
                Self::sidebar_presses(cx),
                cx,
            )
        };
        Self::covering(names::SIDEBAR_BACKDROP, place, cx).child(
            div()
                .named(names::SIDEBAR)
                .absolute()
                .top_0()
                .bottom_0()
                .left(px((place - 1.) * width))
                .w(px(width))
                .occlude()
                .child(covers(px(0.)))
                .child(content),
        )
    }

    /// Makes the main area darker the further something is over it, and a press there closes that.
    fn covering(backdrop: Name, place: f32, cx: &Context<Self>) -> Div {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .child(
                div()
                    .named(backdrop)
                    .absolute()
                    .size_full()
                    .bg(gpui::black().opacity(0.5 * place))
                    .child(shades(0.5 * place))
                    .on_click(Self::press_close(cx.weak_entity())),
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
        let actions = self.screen.as_ref().and_then(|own| own.actions.clone());
        let actions = actions.filter(|_| !compact);
        let on_phones = self.on_phones.clone().filter(|_| compact);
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
            )
            .children(actions)
            .children(on_phones.map(|view| div().ml_auto().child(view)))
            .children(self.header_toggle(layout, buttons, cx));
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

/// The header that the main area of this window has room for.
pub fn header_in(window: &Window, cx: &App) -> Header {
    match window.root::<Shell>().flatten() {
        Some(shell) => {
            arrange(&viewport(window), &shell.read(cx).intent)
                .center
                .header
        }
        // A screen that stands alone, as in a test of only this screen.
        None if viewport(window).is_compact() => Header::Compact,
        None => Header::Full,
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
        let shell = shell.as_ref().map(|shell| shell.read(cx));
        let is_display_open = shell.is_some_and(|shell| shell.is_display_open);
        let known = shell.map(|shell| (shell.intent.clone(), shell.usage_row()));
        let (intent, usage) = known.unwrap_or_default();
        let layout = arrange(&viewport(window), &intent);
        div().w_full().flex_none().when(layout.compact, |top| {
            let close = Shell::press_close(self.shell.clone());
            let display = Shell::press_display(self.shell.clone());
            let shell = self.shell.clone();
            let press: Press = Box::new(move |_, _, cx| {
                // Without the shell nobody could hear it.
                let _ = shell.update(cx, |_, cx| cx.emit(Asked::Usage));
            });
            top.child(sidebar::top_of_list(
                &layout,
                (usage, press),
                !intent.touch,
                close,
                display,
                is_display_open,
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
        if let Some(menu) = self.menus.rest.clone().filter(|_| !layout.compact) {
            (menu.show)(&layout.footer(self.has_usage).rest, cx);
        }
        let is_focused = self.has_focus_mode(&layout);
        let has_sidebar = matches!(self.stage, Stage::Started)
            && self.is_sidebar_open(window)
            && layout.sidebar.region.placement != Placement::Hidden;
        cx.defer(move |cx| toast::follow_sidebar(has_sidebar, cx));
        let buttons = self.window_buttons(window);
        let drawn = buttons == WindowButtons::Drawn;
        // A window that fills the screen has no edge to grab.
        let has_grips = drawn && !window.is_maximized();
        let theme = cx.theme();
        let root = div()
            .capture_key_down(cx.listener(|_, event, window, cx| {
                cx.emit(Active);
                keys::hear_key(event, window, cx);
            }))
            .on_modifiers_changed(|event, window, cx| keys::hold(event.modifiers, window, cx))
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(theme.colors.surface0)
            .text_color(theme.colors.foreground)
            .font_family(font::interface(cx))
            .text_size(theme.font_sizes.base)
            .child(follow_mouse())
            .child(activity::hear(cx.weak_entity()));
        let sheets: Vec<_> = self.sheets.iter().map(|sheet| sheet.view.clone()).collect();
        let toasts = toast::place(&viewport(window), &layout, self.has_tabs && !is_focused)
            .child(self.toasts.clone());
        let quitting = self.is_quitting.then(|| quitting(window, theme));
        let downloads = download::place(&viewport(window)).child(self.downloads.clone());
        let window_buttons = drawn.then(|| window_buttons::draw(window, theme));
        let grips = has_grips.then(window_buttons::grips).into_iter().flatten();
        let front = match self.stage {
            Stage::Starting => Some(splash(theme).into_any_element()),
            Stage::Failed | Stage::Welcome | Stage::Started if self.front.is_some() => {
                self.front.clone().map(gpui::IntoElement::into_any_element)
            }
            Stage::Failed => {
                let why = self.failed_start.clone();
                why.map(gpui::IntoElement::into_any_element)
            }
            Stage::Welcome => {
                let bottom = viewport(window).safe_area.bottom;
                let shell = cx.entity();
                let ask = |asked: Asked| -> Press {
                    let shell = shell.clone();
                    Box::new(move |_, _, cx| shell.update(cx, |_, cx| cx.emit(asked)))
                };
                let start = welcome(ask, layout.sizing, bottom, window, cx);
                Some(start.into_any_element())
            }
            Stage::Started => None,
        };
        // A finger on a sheet moves that.
        let can_swipe =
            self.sheets.is_empty() && layout.sidebar.region.placement == Placement::Over;
        let covering = layout.sidebar.region.placement != Placement::Docked
            && self.slide.how_far(Overlay::Sidebar) > 0.;
        if let Some(front) = front {
            let is_over = layout.compact && self.stage == Stage::Started;
            let is_reached = self.is_front_at_start || self.intent.overlay == Overlay::Sidebar;
            return root
                .when(is_over && can_swipe && is_reached, |root| {
                    root.child(Self::follow_finger(cx))
                })
                .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
                .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
                .child(front)
                .when(is_over && covering, |root| {
                    root.child(self.covering_sidebar(&layout, buttons, cx))
                })
                .children(sheets)
                .child(downloads)
                .children(self.over.clone())
                .child(toasts)
                .children(quitting)
                .children(window_buttons)
                .children(grips)
                .into_any_element();
        }
        let docked = layout.sidebar.region.placement == Placement::Docked;
        let explorer = self.covering_explorer(&layout, buttons, cx);
        let corner_toggle = Self::keeps_toggle_at_corner(&layout, buttons)
            .then(|| self.corner_toggle(&layout, cx))
            .flatten();
        root.on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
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
                            .when(!self.is_header_hidden && !is_focused, |main| {
                                main.child(self.header(&layout, buttons, cx))
                            })
                            .children(self.screen.as_ref().map(|screen| {
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .child(screen.body.clone())
                            })),
                    )
                    .children(self.docked_explorer(&layout, buttons, cx)),
            )
            .when(covering, |root| {
                root.child(self.covering_sidebar(&layout, buttons, cx))
            })
            .when(layout.toggle_owner == ToggleOwner::Window, |root| {
                root.child(self.window_toggle(&layout, cx))
            })
            .children(corner_toggle)
            .children(explorer)
            .when(self.resize.is_some(), |root| {
                root.cursor(CursorStyle::ResizeColumn)
                    .child(Self::follow_pointer(cx))
            })
            .children(sheets)
            .child(downloads)
            .children(self.over.clone())
            .child(toasts)
            .children(quitting)
            .children(window_buttons)
            .children(grips)
            .into_any_element()
    }
}
