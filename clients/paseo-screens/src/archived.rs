//! The chat of an archived agent. In place of the message box, it has a way to make the agent active
//! again.

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, FontWeight, Window, div, px, rgba};
use paseo_client::directory::{ArchiveWish, Wanted};
use paseo_ui::control::Press;
use paseo_ui::font::line_height;
use paseo_ui::form;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner, spinner_of};
use paseo_ui::names::Named;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::AgentKey;

use crate::archiving::DIVERGED;
use crate::boxes::{SPACE, is_compact};
use crate::daemon::History;
use crate::names;
use crate::screens::Screens;

const SPINNER: gpui::Pixels = px(14.);
/// It is as dark in a light theme.
const COVER: u32 = 0x080a_0edb;

/// Why the last try to make an agent active failed, by the agent.
pub(crate) type Failures = BTreeMap<AgentKey, String>;

/// What the user can do with the agent of a chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    Active,
    /// It is about to be archived, but does not show so yet.
    Leaving,
    Archived,
    /// The daemon was asked to make it active.
    Returning,
}

impl Screens {
    pub(crate) fn standing(&self, agent: &AgentKey) -> Standing {
        let wanted = self.hosts.archiving(agent);
        let own = self.agent(agent);
        let archived = own.and_then(|agent| agent.said.archived_at.iter().flatten().next());
        match (archived, wanted) {
            (Some(_), Some(Wanted::Active)) => Standing::Returning,
            (Some(_), _) => Standing::Archived,
            (None, Some(Wanted::Archived)) => Standing::Leaving,
            (None, _) => Standing::Active,
        }
    }

    /// Whether the user can write to the agent. A sheet is only for looking.
    pub(crate) fn has_box(&self, agent: &AgentKey) -> bool {
        self.standing(agent) == Standing::Active && !self.is_in_sheet(agent)
    }

    fn unarchive(&mut self, agent: &AgentKey, window: &Window, cx: &mut Context<Self>) {
        let is_connected = self.hosts.told(agent.host()).is_connected;
        let daemon = self.hosts.daemon(agent.host()).filter(|_| is_connected);
        let Some(daemon) = daemon.filter(|_| self.standing(agent) == Standing::Archived) else {
            return;
        };
        self.failures.remove(agent);
        let answer = daemon.archive(ArchiveWish {
            shows: false,
            ..ArchiveWish::new(agent.id().as_str(), Wanted::Active)
        });
        let agent = agent.clone();
        cx.spawn_in(window, async move |screens, cx| {
            let answer = answer.await;
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, _, cx| match answer {
                Ok(History::Same) => {}
                Ok(History::Diverged) => {
                    toast::show(Toast::warning(DIVERGED), cx);
                }
                Err(why) => screens.stays_archived(agent, why.to_string(), cx),
            });
        })
        .detach();
        cx.notify();
    }

    /// The text shows below the button, unless the chat has closed.
    fn stays_archived(&mut self, agent: AgentKey, why: String, cx: &mut Context<Self>) {
        if self.open_agents().any(|open| open == agent) {
            self.failures.insert(agent, why);
            cx.notify();
        } else {
            toast::show(Toast::error(why), cx);
        }
    }

    pub(crate) fn draw_archived(
        &self,
        agent: &AgentKey,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let (colors, size) = (&theme.colors, theme.font_sizes.base);
        let is_returning = self.standing(agent) == Standing::Returning;
        let (name, x, y) = match (is_returning, is_compact(window)) {
            (true, true) => (names::UNARCHIVING, px(16.), px(12.)),
            (true, false) => (names::UNARCHIVING, px(24.), px(16.)),
            (false, true) => (names::ARCHIVED, px(16.), px(12.)),
            (false, false) => (names::ARCHIVED, px(24.), px(16.)),
        };
        let sizing = if is_compact(window) {
            Sizing::Touch
        } else {
            Sizing::Pointer
        };
        let row = div()
            .min_h(form::height(sizing))
            .flex()
            .items_center()
            .justify_center()
            .gap_3()
            .text_color(colors.foreground_muted);
        let row = if is_returning {
            row.child(spinner_of(
                names::UNARCHIVING_SPINNER,
                SPINNER,
                colors.foreground_muted,
            ))
            .child("Unarchiving...")
        } else {
            let own = agent.clone();
            let press: Press = Box::new(cx.listener(move |screens, _, window, cx| {
                screens.unarchive(&own, window, cx);
            }));
            let button = TextButton::new(names::UNARCHIVE, "Unarchive", Look::Second)
                .icon_of(Icon::ArchiveRestore, icon::SM)
                .disabled(!self.hosts.told(agent.host()).is_connected);
            row.child("This agent is archived")
                .child(button.draw(sizing, window, cx).on_click(press))
        };
        let why = self.failures.get(agent).filter(|_| !is_returning);
        div()
            .w_full()
            // The one below comes on top of what every box has there.
            .py(SPACE)
            .flex()
            .flex_col()
            .gap_2()
            .text_size(size)
            .line_height(line_height(size, window))
            .child(
                div()
                    .named(name)
                    .px(x)
                    .py(y)
                    .rounded(radius::XL2)
                    .bg(colors.surface1)
                    .border_1()
                    .border_color(colors.border)
                    .child(row),
            )
            .children(why.map(|why| {
                let why = why.clone();
                div()
                    .named(names::UNARCHIVE_ERROR)
                    .text_center()
                    .text_color(colors.signals.status_danger)
                    .child(why)
            }))
    }
    /// Covers the chat of an agent while its daemon archives it.
    pub(crate) fn draw_archiving(
        &self,
        agent: &AgentKey,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        if self.standing(agent) != Standing::Leaving {
            return None;
        }
        let colors = &cx.theme().colors;
        let size = cx.theme().font_sizes.base;
        let sign = spinner(
            names::ARCHIVING_SPINNER,
            SpinnerSize::Large,
            colors.foreground,
        );
        let cover = div()
            .named(names::ARCHIVING)
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(COVER))
            .px_8()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .text_center()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(colors.foreground_muted)
            .child(sign)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.foreground)
                    .child("Archiving agent..."),
            )
            .child("Please wait while we archive this agent.");
        Some(cover.into_any_element())
    }
}
