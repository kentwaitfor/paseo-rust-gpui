//! The chat of an archived agent. In place of the message box, it has a way to make the agent active
//! again.

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{Context, Div, Window, div, px};
use paseo_client::directory::{ArchiveWish, Wanted};
use paseo_ui::control::Press;
use paseo_ui::font::line_height;
use paseo_ui::form;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::spinner_of;
use paseo_ui::names::Named;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::Subject;

use crate::archiving::DIVERGED;
use crate::boxes::{SPACE, is_compact};
use crate::daemon::History;
use crate::names;
use crate::screens::Screens;

const SPINNER: gpui::Pixels = px(14.);

/// Why the last try to make an agent active failed, by the ID of the agent.
pub(crate) type Failures = BTreeMap<String, String>;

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
    pub(crate) fn standing(&self, agent: &str) -> Standing {
        let wanted = self.told.directory.archiving.get(agent);
        let own = self.agent(agent);
        let archived = own.and_then(|agent| agent.said.archived_at.iter().flatten().next());
        match (archived, wanted) {
            (Some(_), Some(Wanted::Active)) => Standing::Returning,
            (Some(_), _) => Standing::Archived,
            (None, Some(Wanted::Archived)) => Standing::Leaving,
            (None, _) => Standing::Active,
        }
    }

    /// Whether the user can write to the agent.
    pub(crate) fn has_box(&self, agent: &str) -> bool {
        self.standing(agent) == Standing::Active
    }

    fn unarchive(&mut self, agent: &str, window: &Window, cx: &mut Context<Self>) {
        if !self.told.is_connected || self.standing(agent) != Standing::Archived {
            return;
        }
        self.failures.remove(agent);
        let answer = self.daemon.archive(ArchiveWish {
            shows: false,
            ..ArchiveWish::new(agent, Wanted::Active)
        });
        let agent = agent.to_owned();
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
    fn stays_archived(&mut self, agent: String, why: String, cx: &mut Context<Self>) {
        let own = Subject::Agent(agent);
        let is_open = self.tabs.values().any(|tabs| tabs.open().contains(&own));
        let Subject::Agent(agent) = own else { return };
        if is_open {
            self.failures.insert(agent, why);
            cx.notify();
        } else {
            toast::show(Toast::error(why), cx);
        }
    }

    pub(crate) fn draw_archived(&self, agent: &str, window: &Window, cx: &Context<Self>) -> Div {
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
            let own = agent.to_owned();
            let press: Press = Box::new(cx.listener(move |screens, _, window, cx| {
                screens.unarchive(&own, window, cx);
            }));
            let button = TextButton::new(names::UNARCHIVE, "Unarchive", Look::Second)
                .icon_of(Icon::ArchiveRestore, icon::SM)
                .disabled(!self.told.is_connected);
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
}
