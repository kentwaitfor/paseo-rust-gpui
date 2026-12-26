//! Short messages over everything else, which go by themselves.
//!
//! ```ignore
//! toast::show(Toast::copied(Some("terminal ID")), cx);
//! toast::show(Toast::error("Unable to copy"), cx);
//! let undo = Button::new(names::UNDO, "Undo", |id, _, cx| { toast::dismiss(id, cx); … });
//! toast::show(Toast::new("Agent archived").button(undo).stays(Duration::from_secs(6)), cx);
//! ```
//!
//! As in the original, there is one at a time, and a new one takes the place of the old one. What the
//! list in the sidebar has to say has a place of its own at the end of that list, with
//! [`show_in_sidebar`]. Something can stay below it there, with [`keep_in_sidebar`].

mod bar;

mod notice;

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Context, Div, Entity, Global, Pixels, Role, SharedString, Stateful,
    Subscription, Task, Window, canvas, div, point, px, relative,
};

use self::bar::Kept;
pub use self::bar::{Bar, BarEvent};
pub use crate::button::Use;
use crate::button::{Look, text_button};
use crate::color::Color;
use crate::control::Control;
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::{Header, Layout, Placement, Sizing, Viewport};
use crate::loader::spinner_of;
use crate::names::{Name, Named};
use crate::shortcuts::KeyHint;
use crate::system_view::covers;
use crate::theme::{ActiveTheme, Theme, radius};

pub use notice::Notice;

pub const TOAST: Name = Name::new("app-toast");
pub const MESSAGE: Name = Name::new("app-toast-message");
/// Not in Paseo, where it has none.
pub const SPINNER: Name = Name::new("app-toast-spinner");

/// Below the last row of the list in the sidebar.
pub const ROOM: Name = Name::new("sidebar-toast-clearance");

const STAYS: Duration = Duration::from_millis(2200);
const ERROR_STAYS: Duration = Duration::from_millis(3200);
const FADE: Duration = Duration::from_millis(140);
const MOST: Pixels = px(480.);
const ICON: Pixels = px(18.);
/// Between a message with a button and its edge.
const INSET: Pixels = px(6.);
/// Between a message and the edges of the sidebar.
const SIDEBAR_INSET: f32 = 8.;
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
    said: Option<SharedString>,
    shortcut: Option<KeyHint>,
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
            said: None,
            shortcut: None,
            is_outlined: false,
            act: Rc::new(act),
        }
    }

    /// What a screen reader says, if that is more than what is written on it.
    #[must_use]
    pub fn says(mut self, label: impl Into<SharedString>) -> Self {
        self.said = Some(label.into());
        self
    }

    /// The keys that do the same. It only shows them.
    #[must_use]
    pub fn shortcut(mut self, shortcut: impl Into<KeyHint>) -> Self {
        self.shortcut = Some(shortcut.into());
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
pub struct Id {
    place: Place,
    count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    App,
    Sidebar,
}

/// Shows a message in place of the one that is there. One without text is not shown.
pub fn show(toast: Toast, cx: &mut App) -> Id {
    show_at(Place::App, toast, cx)
}

/// Shows a message over the end of the list in the sidebar, or where the others are if the sidebar
/// is closed. It goes with the sidebar.
pub fn show_in_sidebar(toast: Toast, cx: &mut App) -> Id {
    show_at(place_of_sidebar(cx), toast, cx)
}

fn place_of_sidebar(cx: &App) -> Place {
    if cx.global::<Handle>().is_sidebar_open {
        Place::Sidebar
    } else {
        Place::App
    }
}

fn show_at(place: Place, toast: Toast, cx: &mut App) -> Id {
    let toasts = Toasts::at(place, cx);
    let (id, before) = toasts.update(cx, |toasts, cx| toasts.show(toast, cx));
    if let Some(gone) = before {
        gone(Gone::Replaced, cx);
    }
    id
}

/// Lets a message go, if it is still there.
pub fn dismiss(id: Id, cx: &mut App) {
    dismiss_in(&Toasts::at(id.place, cx), id, cx);
}

fn dismiss_in(toasts: &Entity<Toasts>, id: Id, cx: &mut App) {
    if let Some(gone) = toasts.update(cx, |toasts, cx| toasts.dismiss(id, cx)) {
        gone(Gone::Dismissed, cx);
    }
    if toasts.read(cx).is_quiet() {
        let waiting = toasts.update(cx, |toasts, _| std::mem::take(&mut toasts.waiting));
        for act in waiting {
            act(cx);
        }
    }
}

/// Says something else in place of a message, as a warning. It does not stay longer for that.
pub fn warn_instead(id: Id, text: impl Into<SharedString>, cx: &mut App) {
    say_instead(id, Kind::Warning, text.into(), cx);
}

/// The same, as an error.
pub fn fail_instead(id: Id, text: impl Into<SharedString>, cx: &mut App) {
    say_instead(id, Kind::Error, text.into(), cx);
}

fn say_instead(id: Id, kind: Kind, text: SharedString, cx: &mut App) {
    Toasts::at(id.place, cx).update(cx, |toasts, cx| {
        if let Some(shown) = toasts.current.as_mut().filter(|shown| shown.id == id) {
            shown.toast.text = text;
            shown.toast.kind = kind;
            cx.notify();
        }
    });
}

/// Does something as soon as nothing is shown where [`show_in_sidebar`] shows it now.
pub fn when_sidebar_is_quiet(act: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    let toasts = Toasts::at(place_of_sidebar(cx), cx);
    if toasts.read(cx).is_quiet() {
        act(cx);
    } else {
        toasts.update(cx, |toasts, _| toasts.waiting.push(Box::new(act)));
    }
}

/// Shows this bar below the messages in the sidebar, or takes it away. It is only to see while the
/// sidebar is open.
pub fn keep_in_sidebar(bar: Option<Bar>, cx: &mut App) {
    Toasts::at(Place::Sidebar, cx).update(cx, |toasts, cx| toasts.keep(bar, cx));
}

/// Tells whether the sidebar is there to show messages. They do not outlast it.
pub(crate) fn follow_sidebar(is_open: bool, cx: &mut App) {
    if cx.global::<Handle>().is_sidebar_open == is_open {
        return;
    }
    cx.global_mut::<Handle>().is_sidebar_open = is_open;
    let there = Toasts::at(Place::Sidebar, cx);
    let shown = there.read(cx).current.as_ref().map(|shown| shown.id);
    if is_open {
        return;
    }
    if let Some(id) = shown {
        dismiss(id, cx);
    }
    let kept = &there.read(cx).kept;
    let bar = kept.bar.clone().filter(|_| !kept.is_leaving);
    if let Some(bar) = bar {
        (bar.hear)(BarEvent::Hidden, cx);
    }
}

/// Room at the end of the list in the sidebar, as high as what a message covers there, so that the
/// last row can be scrolled clear of it.
pub fn room_in_sidebar(cx: &mut App) -> AnyView {
    let toasts = Toasts::at(Place::Sidebar, cx);
    cx.new(|cx| Room {
        _follow: cx.observe(&toasts, |_, _, cx| cx.notify()),
        toasts,
    })
    .into()
}

pub(crate) fn init(cx: &mut App) {
    let mut toasts = |place| cx.new(|cx| Toasts::new(place, cx));
    let handle = Handle {
        app: toasts(Place::App),
        sidebar: toasts(Place::Sidebar),
        is_sidebar_open: false,
    };
    cx.set_global(handle);
}

struct Handle {
    app: Entity<Toasts>,
    sidebar: Entity<Toasts>,
    is_sidebar_open: bool,
}

impl Global for Handle {}

struct Room {
    toasts: Entity<Toasts>,
    _follow: Subscription,
}

impl Render for Room {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let toasts = self.toasts.read(cx);
        let now = (toasts.clock)(cx);
        if toasts.room.is_moving(now) {
            window.request_animation_frame();
        }
        div().named(ROOM).flex_none().h(px(toasts.room.part(now)))
    }
}

type Later = Box<dyn FnOnce(&mut App)>;

/// The place of the messages, which the shell draws.
pub(crate) struct Toasts {
    place: Place,
    current: Option<Shown>,
    fade: Fade,
    kept: Kept,
    /// Of what is shown, as it was drawn last.
    height: f32,
    /// What the message covers of the list below it.
    room: Fade,
    count: u64,
    /// For when nothing is shown.
    waiting: Vec<Later>,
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

/// From one number to another, such as between nothing and all of it to see.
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
    fn new(place: Place, cx: &App) -> Self {
        let opened = cx.background_executor().now();
        Self {
            place,
            current: None,
            fade: Fade::HIDDEN,
            kept: Kept::NONE,
            height: 0.,
            room: Fade::HIDDEN,
            count: 0,
            waiting: vec![],
            clock: Box::new(move |cx| cx.background_executor().now() - opened),
        }
    }

    pub(crate) fn of_app(cx: &App) -> Entity<Self> {
        Self::at(Place::App, cx)
    }

    pub(crate) fn of_sidebar(cx: &App) -> Entity<Self> {
        Self::at(Place::Sidebar, cx)
    }

    fn at(place: Place, cx: &App) -> Entity<Self> {
        let handle = cx.global::<Handle>();
        match place {
            Place::App => handle.app.clone(),
            Place::Sidebar => handle.sidebar.clone(),
        }
    }

    fn is_quiet(&self) -> bool {
        let shown = self.current.as_ref();
        shown.is_none_or(|shown| matches!(shown.stay, Stay::Leaving))
    }

    /// Changes the room if there is a message now, or none, or a higher one.
    fn cover(&mut self, now: Duration) {
        let shows_some = !self.is_quiet() || !self.kept.is_leaving;
        let covered = if shows_some && self.height > 0. {
            self.height + SIDEBAR_INSET
        } else {
            0.
        };
        if self.room.to != covered {
            self.room = self.room.towards(covered, now);
        }
    }

    fn keep(&mut self, bar: Option<Bar>, cx: &mut Context<Self>) {
        let now = (self.clock)(cx);
        let is_leaving = bar.is_none();
        if self.kept.is_leaving != is_leaving {
            self.kept.is_leaving = is_leaving;
            let to = if is_leaving { 0. } else { 1. };
            self.kept.fade = self.kept.fade.towards(to, now);
        } else if is_leaving {
            return;
        }
        if bar.is_some() {
            self.kept.bar = bar;
        }
        self.cover(now);
        cx.notify();
    }

    fn measured(&mut self, height: f32, cx: &mut Context<Self>) {
        if self.height != height {
            self.height = height;
            self.cover((self.clock)(cx));
            cx.notify();
        }
    }

    fn show(&mut self, toast: Toast, cx: &mut Context<Self>) -> (Id, Option<WhenGone>) {
        self.count += 1;
        let id = Id {
            place: self.place,
            count: self.count,
        };
        if toast.text.trim().is_empty() {
            return (id, None);
        }
        if self.is_quiet() {
            self.fade = self.fade.towards(1., (self.clock)(cx));
        }
        let stay = match toast.stays {
            Some(time) => self.until(id, time, cx),
            None => Stay::On,
        };
        let before = self.current.replace(Shown { id, toast, stay });
        self.cover((self.clock)(cx));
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
        let gone = shown.toast.gone.take();
        self.cover(now);
        cx.notify();
        gone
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
        let buttons = toast.buttons.iter();
        let buttons = buttons.map(|button| draw_button(id, button, is_leaving, sizing, window, cx));
        let edge = toast.kind.edge(theme);
        card(toast.name.clone(), toast.text.clone(), edge, theme)
            .child(covers(radius::XL2))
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

/// What a message is on.
fn card(name: Name, label: SharedString, edge: Color, theme: &Theme) -> Stateful<Div> {
    div()
        .named(name)
        .role(Role::Alert)
        .aria_label(label)
        .max_w_full()
        .flex()
        .items_center()
        .gap_2()
        .bg(theme.colors.surface0)
        .border_1()
        .border_color(edge)
        .shadow(shadow(theme))
        .child(covers(radius::XL2))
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
    let drawn = text_button(
        named,
        Look::Small,
        button.shortcut,
        Use::Ready,
        sizing,
        window,
        cx,
    );
    let line = cx.theme().colors.border_accent;
    let drawn = drawn.when_some(button.said.clone(), Control::says);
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

pub(crate) fn shadow(theme: &Theme) -> Vec<gpui::BoxShadow> {
    let shadow = theme.shadows.md;
    vec![gpui::BoxShadow {
        color: shadow.color.into(),
        offset: point(px(0.), shadow.drop),
        // GPUI's is how far half of it reaches, and that of a browser is twice as much.
        blur_radius: shadow.blur / 2.,
        spread_radius: px(0.),
        inset: false,
    }]
}

pub(crate) fn sizing(window: &Window) -> Sizing {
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
        let bar_moves = self.kept.fade.is_moving(now);
        if is_moving || bar_moves {
            window.request_animation_frame();
        }
        let has_left = |shown: &mut Shown| matches!(shown.stay, Stay::Leaving) && !is_moving;
        self.current.take_if(has_left);
        if self.kept.is_leaving && !bar_moves {
            self.kept.bar = None;
        }
        let place = self.place;
        let slot = |card, fade: Fade| {
            let boundary = match place {
                Place::App => div().w(relative(0.92)).max_w(MOST),
                Place::Sidebar => div().w_full(),
            };
            div()
                .w_full()
                .flex()
                .justify_center()
                .opacity(fade.part(now))
                .child(boundary.flex().justify_center().child(card))
        };
        let shown = self.current.as_ref();
        let shown = shown.map(|shown| slot(self.card(shown, window, cx), self.fade));
        let bar = self.kept.bar.as_ref();
        let bar = bar.map(|bar| {
            let card = bar.draw(self.kept.is_leaving, window, cx);
            slot(card, self.kept.fade)
        });
        if shown.is_none() && bar.is_none() {
            return div();
        }
        let toasts = cx.entity();
        let measure = canvas(
            move |bounds, _, cx| {
                let height = bounds.size.height.into();
                if toasts.read(cx).height != height {
                    cx.defer(move |cx| toasts.update(cx, |toasts, cx| toasts.measured(height, cx)));
                }
            },
            |_, (), _, _| {},
        );
        div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(SIDEBAR_INSET))
            .child(measure.absolute().size_full())
            .children(shown)
            .children(bar)
    }
}

/// Over the end of the list in the sidebar, or of what is left of it above what floats over it.
pub(crate) fn over_list(end: f32, cx: &App) -> Div {
    div()
        .absolute()
        .left(px(SIDEBAR_INSET))
        .right(px(SIDEBAR_INSET))
        .bottom(px(end + SIDEBAR_INSET))
        .child(Toasts::of_sidebar(cx))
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
