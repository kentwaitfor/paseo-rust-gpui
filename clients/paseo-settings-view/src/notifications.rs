//! What the app tells a person while they look elsewhere.
//!
//! Not there yet: the permission and the sound of the system, and hiding what a message to a phone
//! is about. Both come with the notifications themselves.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, SharedString, Stateful, Window, div, px};
use paseo_settings::{Happening, Notifications as Wanted};
use paseo_ui::control::Press;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::switch::switch;
use paseo_ui::theme::ActiveTheme;

use crate::choices::Choices;
use crate::names;
use paseo_ui::card::{Room, line, row, rows, section};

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
    sizing: Sizing,
}

impl Notifications {
    pub(crate) fn new(choices: Entity<Choices>, cx: &mut Context<Self>) -> Self {
        cx.observe(&choices, |_, _, cx| cx.notify()).detach();
        Self {
            choices,
            sizing: Sizing::Pointer,
        }
    }

    /// Call it before each time it is drawn.
    pub(crate) const fn fit(&mut self, sizing: Sizing) {
        self.sizing = sizing;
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
    }
}
