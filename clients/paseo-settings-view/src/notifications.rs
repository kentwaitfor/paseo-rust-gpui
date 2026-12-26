//! What the app tells a person while they look elsewhere.
//!
//! Not there yet: hiding what a message to a phone is about, which comes with those messages.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, SharedString, Stateful, Window, div, px};
use paseo_notifications::{Board, Notice, Permission, Place, Sent, System};
use paseo_settings::{Happening, Notifications as Wanted};
use paseo_ui::alert::{Alert, Kind, Size};
use paseo_ui::control::Press;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::switch::switch;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::choices::Choices;
use crate::names;
use paseo_ui::card::{Beside, Room, line, row, rows, section, section_with};

/// What shows notices through the system that the app runs on.
pub type Notices = Board<Box<dyn System>>;

/// Something that can be told or not.
#[derive(Debug, Clone)]
enum Turn {
    All,
    What(Happening),
    Plugins,
    Plugin(SharedString),
}

impl Turn {
    fn name(&self) -> Name {
        match self {
            Self::All => names::NOTIFICATIONS,
            Self::What(what) => names::happening(*what),
            Self::Plugins => names::PLUGIN_NOTIFICATIONS,
            Self::Plugin(id) => names::plugin_notifications(id),
        }
    }

    fn is_on(&self, wanted: &Wanted) -> bool {
        match self {
            Self::All => wanted.are_on,
            Self::What(what) => wanted.tells(*what),
            Self::Plugins => wanted.plugins.are_on,
            Self::Plugin(id) => !wanted.plugins.muted().iter().any(|muted| *muted == **id),
        }
    }

    fn set(&self, is_on: bool, wanted: &mut Wanted) {
        match self {
            Self::All => wanted.are_on = is_on,
            Self::What(what) => wanted.tell(*what, is_on),
            Self::Plugins => wanted.plugins.are_on = is_on,
            Self::Plugin(id) => wanted.plugins.mute(id, !is_on),
        }
    }

    fn texts(&self, wanted: &Wanted) -> (SharedString, Option<&'static str>) {
        let (title, hint) = match self {
            Self::All if wanted.are_on => (
                "Enable notifications",
                "Receive notifications from agents, terminals, and plugins on this device",
            ),
            Self::All => (
                "Enable notifications",
                "All notifications, including plugins, are paused on this device",
            ),
            Self::What(Happening::AgentPermission) => {
                ("Agent needs permission", "Approvals, plans, and questions")
            }
            Self::What(Happening::AgentError) => {
                ("Agent errored", "When an agent stops with an error")
            }
            Self::What(Happening::AgentFinished) => {
                ("Agent finished", "When an agent completes a turn")
            }
            Self::What(Happening::TerminalNeedsInput) => (
                "Terminal needs input",
                "When a terminal command is waiting for input",
            ),
            Self::What(Happening::TerminalFinished) => {
                ("Terminal finished", "When a terminal command finishes")
            }
            Self::Plugins => (
                "Plugin notifications",
                "Allow installed plugins to send notifications",
            ),
            Self::Plugin(id) => return (id.clone(), None),
        };
        (title.into(), Some(hint))
    }
}

pub(crate) struct Notifications {
    choices: Entity<Choices>,
    notices: Option<Entity<Notices>>,
    /// The permission when somebody last looked. As in Paseo, the page does not follow the system.
    seen: Permission,
    /// The person was asked for the permission here, and did not answer yet.
    is_asking: bool,
    /// What became of the last try.
    tried: Option<Sent>,
    sizing: Sizing,
}

impl Notifications {
    pub(crate) fn new(choices: Entity<Choices>, cx: &mut Context<Self>) -> Self {
        cx.observe(&choices, |this, _, cx| {
            this.tell_sound(cx);
            cx.notify();
        })
        .detach();
        Self {
            choices,
            notices: None,
            seen: Permission::Open,
            is_asking: false,
            tried: None,
            sizing: Sizing::Pointer,
        }
    }

    /// Call it before each time it is drawn.
    pub(crate) const fn fit(&mut self, sizing: Sizing) {
        self.sizing = sizing;
    }

    pub(crate) fn set_notices(&mut self, notices: Entity<Notices>, cx: &mut Context<Self>) {
        // It changes with the answer of the person.
        cx.observe(&notices, |this, _, cx| {
            this.is_asking = false;
            this.look(cx);
        })
        .detach();
        self.notices = Some(notices);
        self.tell_sound(cx);
        self.look(cx);
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        if let Some(notices) = &self.notices {
            self.seen = notices.read(cx).system().permission();
        }
        cx.notify();
    }

    fn tell_sound(&self, cx: &mut Context<Self>) {
        let plays_sound = self.choices.read(cx).desktop().plays_sound();
        if let Some(notices) = &self.notices {
            notices.update(cx, |notices, _| {
                notices.place = Place::Desktop { plays_sound };
            });
        }
    }

    /// Forgets what became of the last try and looks again, as somebody goes to another page.
    pub(crate) fn start_over(&mut self, cx: &mut Context<Self>) {
        self.is_asking = false;
        self.tried = None;
        self.look(cx);
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(notices) = &self.notices else {
            return;
        };
        self.is_asking = notices.update(cx, |notices, _| {
            let is_open = notices.system().permission() == Permission::Open;
            if is_open {
                notices.system_mut().ask();
            }
            is_open
        });
        self.look(cx);
    }

    fn try_out(&mut self, cx: &mut Context<Self>) {
        let notices = self.notices.as_ref();
        self.tried = notices
            .map(|notices| notices.update(cx, |notices, _| notices.tell(Notice::for_trying())));
        cx.notify();
    }

    fn system(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let permission = self.seen;
        let is_granted = permission == Permission::Granted;
        // As in Paseo, it only says why there is no use in asking.
        let hint = match permission {
            Permission::Granted | Permission::Open => None,
            Permission::Denied | Permission::Unsupported => Some(permission.describe().into()),
        };
        let state = if is_granted {
            granted(window, cx).into_any_element()
        } else {
            let label = if self.is_asking {
                "Requesting..."
            } else {
                "Request"
            };
            TextButton::new(names::ASK_FOR_PERMISSION, label, Look::Outlined)
                .disabled(self.is_asking)
                .draw(self.sizing, window, cx)
                .on_click(Box::new(cx.listener(|this, _, _, cx| this.ask(cx))))
                .into_any_element()
        };
        let plays_sound = self.choices.read(cx).desktop().plays_sound();
        let press: Press = Box::new(cx.listener(move |this, _, _, cx| {
            this.choices.update(cx, |choices, cx| {
                choices.change_desktop(|own| own.play_sound(!plays_sound), cx)
            });
        }));
        let sound = switch(
            names::PLAY_SOUND,
            "Play sound",
            plays_sound,
            Some(press),
            self.sizing,
            window,
            cx,
        );
        let send = TextButton::new(names::TRY_NOTICE, "Send", Look::Outlined)
            .disabled(!is_granted || self.is_asking)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.try_out(cx))));
        let look = TextButton::new(names::LOOK_AT_PERMISSION, "Refresh", Look::Bare)
            .icon_of(Icon::RotateCw, icon::MD)
            .spoken("Refresh notification permission")
            .disabled(self.is_asking)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.look(cx))));
        let try_hint = if is_granted {
            "Send a notification using these settings"
        } else {
            "Allow notification access before testing"
        };
        let theme = cx.theme();
        let line = |title: &'static str, hint: Option<SharedString>, control: AnyElement| {
            let texts = (title.into(), hint);
            row(texts, (control, Room::Own), self.sizing, theme, window)
        };
        let all = [
            line("Notification permission", hint, state),
            line(
                "Play sound",
                Some("Play a sound when a desktop notification arrives".into()),
                sound.into_any_element(),
            ),
            line(
                "Test notification",
                Some(try_hint.into()),
                send.into_any_element(),
            ),
        ];
        let beside = Beside {
            end: Some(look.into_any_element()),
            ..Beside::default()
        };
        let content = div()
            .child(rows(all, theme))
            .children(self.tried.and_then(|tried| became(tried, window, cx)));
        section_with("System", beside, content, theme, window)
    }

    fn turn(&self, turn: Turn, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let wanted = &self.choices.read(cx).settings().notifications;
        let is_on = turn.is_on(wanted);
        let can_turn = wanted.are_on || matches!(turn, Turn::All);
        let (title, hint) = turn.texts(wanted);
        let name = turn.name();
        let press: Press = Box::new(cx.listener(move |this, _, _, cx| {
            this.choices.update(cx, |choices, cx| {
                choices.change(|settings| turn.set(!is_on, &mut settings.notifications), cx);
            });
        }));
        let press = can_turn.then_some(press);
        let switch = switch(name, title.clone(), is_on, press, self.sizing, window, cx);
        row(
            (title, hint.map(Into::into)),
            (switch.into_any_element(), Room::Own),
            self.sizing,
            cx.theme(),
            window,
        )
    }

    /// Paseo lists the plugins of the hosts here, too. The port has none yet, but it may have been
    /// Paseo that muted one.
    fn plugins(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Div> {
        let plugins = &self.choices.read(cx).settings().notifications.plugins;
        let (are_on, muted) = (plugins.are_on, plugins.muted().to_vec());
        let mut own = vec![self.turn(Turn::Plugins, window, cx)];
        if are_on && muted.is_empty() {
            let theme = cx.theme();
            let size = theme.font_sizes.sm;
            let hint = div()
                .named(names::NO_PLUGINS)
                .text_size(size)
                .line_height(line(size, window))
                .text_color(theme.colors.foreground_muted)
                .child("Installed plugins appear here so you can mute them individually");
            own.push(div().p_4().min_h(px(52.)).child(hint));
        } else if are_on {
            for id in muted {
                own.push(self.turn(Turn::Plugin(id.into()), window, cx));
            }
        }
        own
    }
}

impl Render for Notifications {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let are_on = self.choices.read(cx).settings().notifications.are_on;
        let all = self.turn(Turn::All, window, cx);
        let what = Happening::ALL.map(|what| self.turn(Turn::What(what), window, cx));
        let plugins = self.plugins(window, cx);
        let system = (self.notices.is_some()).then(|| self.system(window, cx));
        let theme = cx.theme();
        let pale = |card: Stateful<Div>| {
            div()
                .when(!are_on, |around| around.opacity(0.5))
                .child(card)
        };
        let all = rows([all], theme).named(names::NOTIFICATIONS_CARD);
        let what = pale(rows(what, theme).named(names::HAPPENINGS_CARD));
        let plugins = pale(rows(plugins, theme).named(names::PLUGINS_CARD));
        div()
            .child(section("Notifications", all, theme, window))
            .child(section("Events", what, theme, window))
            .child(section("Plugins", plugins, theme, window))
            .children(system)
    }
}

/// Stands in place of the button that asks.
fn granted(window: &Window, cx: &gpui::App) -> Stateful<Div> {
    let theme = cx.theme();
    let (size, color) = (theme.font_sizes.sm, theme.colors.foreground_muted);
    let check = Icon::Check.draw(icon::SM, Sizing::Pointer);
    div()
        .named(names::PERMISSION_GRANTED)
        .min_w(px(88.))
        .flex()
        .items_center()
        .justify_center()
        .gap_1()
        .px_2()
        .py(px(4.))
        .rounded(radius::FULL)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.surface3)
        .text_size(size)
        .line_height(line(size, window))
        .text_color(color)
        .child(check.text_color(color))
        .child("Granted")
}

/// Tells what became of a try.
fn became(tried: Sent, window: &Window, cx: &gpui::App) -> Option<Stateful<Div>> {
    let (name, kind, title, text) = match (tried, tried.failure()) {
        (_, Some(why)) => (
            names::NOTICE_NOT_SENT,
            Kind::Error,
            "Unable to send test notification",
            why,
        ),
        (Sent::Shown, None) => (
            names::NOTICE_SENT,
            Kind::Success,
            "Test notification sent",
            "Paseo handed the notification to the operating system.",
        ),
        (Sent::Waits | Sent::NotShown, None) => return None,
    };
    Some(Alert::new(name, (kind, Size::Small), title, text).draw(window, cx))
}
