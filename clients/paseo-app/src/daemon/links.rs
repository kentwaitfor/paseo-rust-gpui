//! Goes to what a link from outside names.

use gpui::{Context, Window};
use paseo_content::links::{Place, SettingsPage};
use paseo_settings_view::{AppPage, Page};
use paseo_ui::shell::Asked;

use super::Daemons;
use super::notices::Goal;
use crate::say;

const fn page(of: SettingsPage) -> AppPage {
    match of {
        SettingsPage::General => AppPage::General,
        SettingsPage::Hosts => AppPage::Hosts,
        SettingsPage::Appearance => AppPage::Appearance,
        SettingsPage::Sidebar => AppPage::Sidebar,
        SettingsPage::Chat => AppPage::Chat,
        SettingsPage::Shortcuts => AppPage::Shortcuts,
        SettingsPage::Notifications => AppPage::Notifications,
        SettingsPage::About => AppPage::About,
    }
}

impl Daemons {
    /// All but the settings need a daemon, so before the first one is to see they wait for it.
    pub(crate) fn open_link(&mut self, to: Place, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown.is_none() && !matches!(to, Place::Settings(_)) {
            self.link = Some(to);
            return;
        }
        // The newest one counts.
        self.link = None;
        match to {
            Place::Agent { server, agent } => self.lead(server, Goal::Agent(agent), window, cx),
            Place::Workspace { server, workspace } => {
                self.lead(server, Goal::Workspace(workspace), window, cx);
            }
            Place::Settings(to) => self.open_settings(to.map(page), window, cx),
            // As in Paseo, whose page for all sessions is gone.
            Place::Sessions => self.leave_front(window, cx),
            // As in Paseo, whose page for opening a project is gone.
            Place::New | Place::OpenProject => {
                self.leave_front(window, cx);
                // Without the shell there is no window any more.
                let _ = self.shell.update(cx, |_, cx| cx.emit(Asked::NewWorkspace));
            }
            Place::Schedules => say("The app has no page for schedules yet."),
        }
    }

    pub(super) fn open_waiting_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(to) = self.link.take() {
            self.open_link(to, window, cx);
        }
    }

    /// Whether something is in front, and the link that waits.
    #[cfg(test)]
    pub(crate) fn link_state(&self, cx: &gpui::App) -> (bool, Option<Place>) {
        let shell = self.shell.upgrade();
        let has_front = shell.is_some_and(|shell| shell.read(cx).has_front());
        (has_front, self.link.clone())
    }

    fn leave_front(&self, window: &mut Window, cx: &mut Context<Self>) {
        // Without the shell there is no window any more.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.leave_front(window, cx));
    }

    fn open_settings(&self, page: Option<AppPage>, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.start_over(cx);
            if let Some(page) = page {
                settings.open(Page::App(page), cx);
            }
        });
        let settings = self.settings.clone().into();
        // Without the shell there is no window any more.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.show_in_front(settings, window, cx));
    }
}
