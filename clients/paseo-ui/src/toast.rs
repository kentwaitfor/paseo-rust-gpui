//! Short messages over everything else, which go by themselves.
//!
//! ```ignore
//! toast::show(Toast::copied(Some("terminal ID")), cx);
//! toast::show(Toast::error("Unable to copy"), cx);
//! let undo = Button::new(names::UNDO, "Undo", |id, _, cx| { toast::dismiss(id, cx); … });
//! toast::show(Toast::new("Agent archived").button(undo).stays(Duration::from_secs(6)), cx);
//! ```
//!
//! As in the original, there is one at a time, and a new one takes the place of the old one.

mod notice;

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, Global, Pixels, Role, SharedString, Stateful, Task,
    Window, div, point, px, relative,
};

use crate::button::{Look, text_button};
use crate::color::Color;
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::{Header, Layout, Placement, Sizing, Viewport};
use crate::loader::spinner_of;
use crate::names::{Name, Named};
use crate::shortcut::Shortcut;
use crate::theme::{ActiveTheme, Theme, radius};

pub use notice::Notice;

pub const TOAST: Name = Name::new("app-toast");
pub const MESSAGE: Name = Name::new("app-toast-message");
/// Not in Paseo, where it has none.
pub const SPINNER: Name = Name::new("app-toast-spinner");

const STAYS: Duration = Duration::from_millis(2200);
const ERROR_STAYS: Duration = Duration::from_millis(3200);
const FADE: Duration = Duration::from_millis(140);
const MOST: Pixels = px(480.);
const ICON: Pixels = px(18.);
/// Between a message with a button and its edge.
const INSET: Pixels = px(6.);
/// The row of tabs, and a little more.
const TABS: f32 = 36. + 2.;

/// These two of Paseo's colors are the same in all of its themes.
const BLUE: Color = Color::hex(0x93_c5_fd);
const AMBER: Color = Color::hex(0xf5_9e_0b);

/// What a message is about. Its icon and its edge show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plain,
    Info,
    Success,
    Warning,
    Error,
}

/// Why a message is there no longer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    /// Its time was over, or somebody called [`dismiss`].
    Dismissed,
    /// Another one took its place.
    Replaced,
}

/// Something to do about a message, such as to undo what it tells.
pub struct Button {
    name: Name,
    label: SharedString,
    shortcut: Option<Shortcut>,
    is_outlined: bool,
    act: Act,
}

type Act = Rc<dyn Fn(Id, &mut Window, &mut App)>;
type WhenGone = Box<dyn FnOnce(Gone, &mut App)>;

impl Button {
    /// The message stays after a press, unless `act` calls [`dismiss`].
    pub fn new(
        name: Name,
        label: impl Into<SharedString>,
        act: impl Fn(Id, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            name,
            label: label.into(),
            shortcut: None,
            is_outlined: false,
            act: Rc::new(act),
        }
    }

    /// The keys that do the same. It only shows them.
    #[must_use]
    pub fn shortcut(mut self, shortcut: Shortcut) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// With a line around it instead of a color of its own, beside one that is more important.
    #[must_use]
    pub fn outlined(mut self) -> Self {
        self.is_outlined = true;
        self
    }
}

pub struct Toast {
    text: SharedString,
    kind: Kind,
    /// It was copied, which has an icon of its own color.
    is_copied: bool,
    is_busy: bool,
    buttons: Vec<Button>,
    stays: Option<Duration>,
    name: Name,
    gone: Option<WhenGone>,
}

impl Toast {
    /// Without an icon.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self::of(Kind::Plain, text)
    }

    pub fn info(text: impl Into<SharedString>) -> Self {
        Self::of(Kind::Info, text)
    }

    pub fn success(text: impl Into<SharedString>) -> Self {
        Self::of(Kind::Success, text)
    }

    pub fn warning(text: impl Into<SharedString>) -> Self {
        Self::of(Kind::Warning, text)
    }

    /// It stays a little longer than the others.
    pub fn error(text: impl Into<SharedString>) -> Self {
        Self::of(Kind::Error, text).stays(ERROR_STAYS)
    }

    /// Tells that something is in the clipboard now, such as `Some("terminal ID")`.
    pub fn copied(what: Option<&str>) -> Self {
        let text = what.map_or_else(|| "Copied".into(), |what| format!("Copied {what}"));
        Self {
            is_copied: true,
            ..Self::success(text)
        }
    }

    /// Tells that something takes a while.
    pub fn busy(text: impl Into<SharedString>) -> Self {
        Self {
            is_busy: true,
            ..Self::new(text)
        }
    }

    fn of(kind: Kind, text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            kind,
            is_copied: false,
            is_busy: false,
            buttons: Vec::new(),
            stays: Some(STAYS),
            name: TOAST,
            gone: None,
        }
    }

    /// If there are several, the text has only one line, as in the original.
    #[must_use]
    pub fn button(mut self, button: Button) -> Self {
        self.buttons.push(button);
        self
    }

    #[must_use]
    pub fn stays(mut self, time: Duration) -> Self {
        self.stays = Some(time);
        self
    }

    /// Until somebody calls [`dismiss`] or another one comes.
    #[must_use]
    pub fn stays_on(mut self) -> Self {
        self.stays = None;
        self
    }

    /// In place of [`TOAST`].
    #[must_use]
    pub fn named(mut self, name: Name) -> Self {
        self.name = name;
        self
    }

    /// Is called once.
    #[must_use]
    pub fn when_gone(mut self, act: impl FnOnce(Gone, &mut App) + 'static) -> Self {
        self.gone = Some(Box::new(act));
        self
    }
}

/// One of the messages that were ever shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Id(u64);

/// Shows a message in place of the one that is there. One without text is not shown.
pub fn show(toast: Toast, cx: &mut App) -> Id {
    let toasts = Toasts::of(cx);
    let (id, before) = toasts.update(cx, |toasts, cx| toasts.show(toast, cx));
    if let Some(gone) = before {
        gone(Gone::Replaced, cx);
    }
    id
}

/// Lets a message go, if it is still there.
pub fn dismiss(id: Id, cx: &mut App) {
    dismiss_in(&Toasts::of(cx), id, cx);
}

fn dismiss_in(toasts: &Entity<Toasts>, id: Id, cx: &mut App) {
    if let Some(gone) = toasts.update(cx, |toasts, cx| toasts.dismiss(id, cx)) {
        gone(Gone::Dismissed, cx);
    }
}

pub(crate) fn init(cx: &mut App) {
    let toasts = cx.new(|cx| Toasts::new(cx));
    cx.set_global(Handle(toasts));
}

struct Handle(Entity<Toasts>);

impl Global for Handle {}

/// The place of the messages, which the shell draws.
pub(crate) struct Toasts {
    current: Option<Shown>,
    fade: Fade,
    count: u64,
    /// The time since the app started.
    clock: Box<dyn Fn(&App) -> Duration>,
}

struct Shown {
    id: Id,
    toast: Toast,
    stay: Stay,
}

/// How much longer a message is there.
enum Stay {
    /// Nobody knows.
    On,
    Until {
        end: Duration,
        _timer: Task<()>,
    },
    /// The mouse is on it. After that, it has this much left.
    Held {
        left: Duration,
    },
    Leaving,
}

/// Between nothing and all of it to see.
#[derive(Debug, Clone, Copy)]
struct Fade {
    from: f32,
    to: f32,
    since: Duration,
}

impl Fade {
    const HIDDEN: Self = Self {
        from: 0.,
        to: 0.,
        since: Duration::ZERO,
    };

    fn part(self, now: Duration) -> f32 {
        let time = now.saturating_sub(self.since).as_secs_f32() / FADE.as_secs_f32();
        self.from + (self.to - self.from) * ease_in_out(time.min(1.))
    }

    fn towards(self, to: f32, now: Duration) -> Self {
        Self {
            from: self.part(now),
            to,
            since: now,
        }
    }

    fn is_moving(self, now: Duration) -> bool {
        self.from != self.to && now.saturating_sub(self.since) < FADE
    }
}

/// The curve of the original's library for motion.
fn ease_in_out(time: f32) -> f32 {
    if time < 0.5 {
        2. * time * time
    } else {
        let rest = 1. - time;
        1. - 2. * rest * rest
    }
}

impl Toasts {
    fn new(cx: &App) -> Self {
        let opened = cx.background_executor().now();
        Self {
            current: None,
            fade: Fade::HIDDEN,
            count: 0,
            clock: Box::new(move |cx| cx.background_executor().now() - opened),
        }
    }

    pub(crate) fn of(cx: &App) -> Entity<Self> {
        cx.global::<Handle>().0.clone()
    }

    fn show(&mut self, toast: Toast, cx: &mut Context<Self>) -> (Id, Option<WhenGone>) {
        self.count += 1;
        let id = Id(self.count);
        if toast.text.trim().is_empty() {
            return (id, None);
        }
        let is_there = self
            .current
            .as_ref()
            .is_some_and(|shown| !matches!(shown.stay, Stay::Leaving));
        if !is_there {
            self.fade = self.fade.towards(1., (self.clock)(cx));
        }
        let stay = match toast.stays {
            Some(time) => self.until(id, time, cx),
            None => Stay::On,
        };
        let before = self.current.replace(Shown { id, toast, stay });
        cx.notify();
        // One that leaves has told it already.
        (id, before.and_then(|before| before.toast.gone))
    }

    fn until(&self, id: Id, time: Duration, cx: &Context<Self>) -> Stay {
        let wait = cx.background_executor().timer(time);
        Stay::Until {
            end: (self.clock)(cx) + time,
            _timer: cx.spawn(async move |_, cx| {
                wait.await;
                cx.update(|cx| dismiss(id, cx));
            }),
        }
    }

    fn dismiss(&mut self, id: Id, cx: &mut Context<Self>) -> Option<WhenGone> {
        let now = (self.clock)(cx);
        let shown = self.current.as_mut().filter(|shown| shown.id == id)?;
        if matches!(shown.stay, Stay::Leaving) {
            return None;
        }
        let stay = std::mem::replace(&mut shown.stay, Stay::Leaving);
        if let Stay::Until { _timer, .. } = stay {
            // This may be what the timer does, so it must not end here.
            _timer.detach();
        }
        self.fade = self.fade.towards(0., now);
        cx.notify();
        shown.toast.gone.take()
    }

    /// While the mouse is on a message, it stays.
    fn hover(&mut self, is_on: bool, cx: &mut Context<Self>) {
        let now = (self.clock)(cx);
        let Some(shown) = &mut self.current else {
            return;
        };
        match shown.stay {
            Stay::Until { end, .. } if is_on => {
                let left = end.saturating_sub(now);
                shown.stay = Stay::Held { left };
            }
            Stay::Held { left } if !is_on => {
                let id = shown.id;
                let stay = self.until(id, left, cx);
                self.current.as_mut().expect("it is there").stay = stay;
            }
            _ => {}
        }
    }

    fn card(&self, shown: &Shown, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let (id, toast) = (shown.id, &shown.toast);
        let is_leaving = matches!(shown.stay, Stay::Leaving);
        let theme = cx.theme();
        let sizing = sizing(window);
        let size = theme.font_sizes.base;
        let message = div()
            .named(MESSAGE)
            .flex_shrink(1.)
            .min_w_0()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(theme.colors.foreground)
            .child(toast.text.clone());
        let shadow = theme.shadows.md;
        let buttons = toast.buttons.iter();
        let buttons = buttons.map(|button| draw_button(id, button, is_leaving, sizing, window, cx));
        div()
            .named(toast.name.clone())
            .role(Role::Alert)
            .aria_label(toast.text.clone())
            .max_w_full()
            .flex()
            .items_center()
            .gap_2()
            .bg(theme.colors.surface0)
            .border_1()
            .border_color(toast.kind.edge(theme))
            .shadow(vec![gpui::BoxShadow {
                color: shadow.color.into(),
                offset: point(px(0.), shadow.drop),
                // GPUI's is how far half of it reaches, and that of a browser is twice as much.
                blur_radius: shadow.blur / 2.,
                spread_radius: px(0.),
                inset: false,
            }])
            // Nobody can press one that leaves.
            .when(!is_leaving, |card| {
                card.occlude().on_hover(cx.listener(|toasts, is_on, _, cx| {
                    toasts.hover(*is_on, cx);
                }))
            })
            .when(toast.is_busy, |card| {
                card.child(spinner_of(SPINNER, ICON, theme.colors.foreground))
            })
            .children(toast.icon(theme).map(|(icon, color)| {
                let icon = icon.draw(ICON, sizing).text_color(color);
                div().flex_none().child(icon)
            }))
            .map(|card| match toast.buttons.len() {
                0 => card.py_2().px_3().rounded(radius::XL2).child(message),
                1 => card
                    .py(INSET)
                    .pl(px(14.))
                    .pr(INSET)
                    .rounded(Look::Small.height(sizing) / 2. + INSET)
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .child(message)
                            .children(buttons),
                    ),
                _ => {
                    let buttons = div().flex_none().flex().gap(INSET).children(buttons);
                    let content = div().min_w_0().flex().items_center().gap_3();
                    let content = content.child(message.truncate()).child(buttons);
                    card.py_2().px_3().rounded(radius::XL2).child(content)
                }
            })
    }
}

fn draw_button(
    id: Id,
    button: &Button,
    is_leaving: bool,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let act = button.act.clone();
    let named = (button.name.clone(), button.label.clone());
    let drawn = text_button(named, Look::Small, button.shortcut, sizing, window, cx);
    let line = cx.theme().colors.border_accent;
    let drawn = drawn.when(button.is_outlined, |button| {
        button.bg(gpui::transparent_black()).border_color(line)
    });
    if is_leaving {
        return drawn.into_any_element();
    }
    drawn
        .on_click(Box::new(move |_, window, cx| act(id, window, cx)))
        .into_any_element()
}

impl Kind {
    fn edge(self, theme: &Theme) -> Color {
        match self {
            Self::Plain | Self::Success => theme.colors.border,
            Self::Info => BLUE,
            Self::Warning => AMBER,
            Self::Error => theme.colors.destructive,
        }
    }
}

impl Toast {
    fn icon(&self, theme: &Theme) -> Option<(Icon, Color)> {
        let colors = &theme.colors;
        Some(match self.kind {
            Kind::Plain => return None,
            Kind::Info => (Icon::Info, BLUE),
            Kind::Success if self.is_copied => (Icon::CircleCheck, colors.foreground),
            Kind::Success => (Icon::CircleCheck, colors.primary),
            Kind::Warning => (Icon::TriangleAlert, AMBER),
            Kind::Error => (Icon::TriangleAlert, colors.destructive),
        })
    }
}

fn sizing(window: &Window) -> Sizing {
    if crate::shell::viewport(window).is_compact() {
        Sizing::Touch
    } else {
        Sizing::Pointer
    }
}

impl Render for Toasts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = (self.clock)(cx);
        let is_moving = self.fade.is_moving(now);
        if is_moving {
            window.request_animation_frame();
        }
        let has_left = |shown: &mut Shown| matches!(shown.stay, Stay::Leaving) && !is_moving;
        self.current.take_if(has_left);
        let Some(shown) = &self.current else {
            return div();
        };
        div()
            .w_full()
            .flex()
            .justify_center()
            .opacity(self.fade.part(now))
            .child(
                div()
                    .w(relative(0.92))
                    .max_w(MOST)
                    .flex()
                    .justify_center()
                    .child(self.card(shown, window, cx)),
            )
    }
}

/// Where messages are: below the header, and below the tabs if there are any, in the middle of what
/// is beside the sidebars then.
pub(crate) fn place(viewport: &Viewport, layout: &Layout, has_tabs: bool) -> Div {
    let has_tabs = has_tabs && layout.center.header == Header::Full;
    let below = viewport.below_header();
    let beside = |is_docked: bool, width: f32| if has_tabs && is_docked { width } else { 0. };
    let sidebar = &layout.sidebar.region;
    let explorer = &layout.explorer;
    let left = beside(sidebar.placement == Placement::Docked, sidebar.width);
    let docked = explorer.visible && explorer.region.placement == Placement::Docked;
    let right = beside(docked, explorer.region.width);
    div()
        .absolute()
        .top(px(below + if has_tabs { TABS + 12. } else { 8. }))
        .left(px(16. + left))
        .right(px(16. + right))
}
