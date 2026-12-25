//! The settings of the app, over its window.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Entity, Window};
use paseo_settings::Device;
use paseo_settings_view::{Choices, Leave, SettingsScreen};
use paseo_ui::shell::{Asked, Shell};
use paseo_ui::storage::Storage;

const DEVICE: Device = if cfg!(target_os = "ios") {
    Device::Phone
} else {
    Device::Desk
};

pub(crate) fn load(storage: &Rc<dyn Storage>, cx: &mut App) -> Entity<Choices> {
    cx.new(|_| Choices::load(DEVICE, storage.clone()))
}

/// Puts into the sidebar what was chosen for it.
fn show_sidebar(shell: &Entity<Shell>, choices: &Entity<Choices>, cx: &mut App) {
    let has_usage = choices.read(cx).settings().sidebar_footer.shows_usage();
    shell.update(cx, |shell, cx| shell.show_usage(has_usage, cx));
}

/// Opens them when the user asks the shell for them. As in Paseo, the key for them also closes them.
pub(crate) fn follow(
    shell: &Entity<Shell>,
    choices: Entity<Choices>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SettingsScreen> {
    show_sidebar(shell, &choices, cx);
    let follower = shell.downgrade();
    cx.observe(&choices, move |choices, cx| {
        if let Some(shell) = follower.upgrade() {
            show_sidebar(&shell, &choices, cx);
        }
    })
    .detach();
    let screen = cx.new(|cx| SettingsScreen::new(shell, choices, window, cx));
    let settings = screen.clone();
    window
        .subscribe(shell, cx, move |shell, asked, window, cx| {
            let is_open = shell.read(cx).has_front();
            match asked {
                Asked::ToggleSettings if is_open => {
                    settings.update(cx, |settings, cx| settings.go_back(window, cx));
                }
                Asked::ToggleSettings | Asked::OpenSettings => {
                    settings.update(cx, SettingsScreen::start_over);
                    let settings = settings.clone().into();
                    shell.update(cx, |shell, cx| shell.show_in_front(settings, window, cx));
                }
                Asked::DirectConnection
                | Asked::PairingLink
                | Asked::AddProject
                | Asked::Diagnostics => {}
            }
        })
        .detach();
    let shell = shell.downgrade();
    window
        .subscribe(&screen, cx, move |_, _: &Leave, window, cx| {
            // Without a shell there is nothing to go back to.
            let _ = shell.update(cx, |shell, cx| shell.leave_front(window, cx));
        })
        .detach();
    screen
}
