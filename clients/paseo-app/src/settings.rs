//! The settings of the app, over its window.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Entity, Window};
use paseo_screens::{
    Beside, Display, Reading, SendBehavior, SendKey, Sending, Services, Shows, Themes,
};
use paseo_settings::{self as settings, Device, Settings};
use paseo_settings_view::{AppPage, Choices, HostPage, Leave, Page, SettingsScreen, choose_theme};
use paseo_ui::shell::{Asked, ProviderWanted, SettingsPage, SettingsWanted, Shell};
use paseo_ui::storage::Storage;
use paseo_workspaces::OpensRequest;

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

fn sending(settings: &Settings) -> Sending {
    Sending {
        behavior: match settings.send_behavior {
            settings::SendBehavior::Interrupt => SendBehavior::Interrupt,
            settings::SendBehavior::Steer => SendBehavior::Steer,
            settings::SendBehavior::Queue => SendBehavior::Queue,
        },
        key: match settings.send_shortcut {
            settings::SendShortcut::Enter => SendKey::Return,
            settings::SendShortcut::ModEnter => SendKey::WithCommand,
        },
    }
}

fn reading(settings: &Settings) -> Reading {
    Reading {
        shows: Shows {
            display: match settings.chat_display {
                settings::ChatDisplay::Full => Display::Full,
                settings::ChatDisplay::CollapseToolCalls => Display::Grouped,
                settings::ChatDisplay::CollapseTurns => Display::Folded,
            },
            thoughts: settings.expands_thoughts,
        },
        has_outline: settings.has_outline,
        has_vim_keys: settings.has_vim_keys,
        beside: Beside {
            explorer_files: settings.side_pane.explorer_files,
            changes: settings.side_pane.diffs,
            chat_files: settings.side_pane.chat_files,
            changed_files: settings.side_pane.diff_files,
            subagents: settings.side_pane.subagents,
            pull_request: match settings.pull_request_place {
                settings::PullRequestPlace::Explorer => OpensRequest::Explorer,
                settings::PullRequestPlace::Main => OpensRequest::Main,
                settings::PullRequestPlace::Side => OpensRequest::Side,
            },
        },
    }
}

fn themes(choices: &Entity<Choices>, cx: &App) -> Themes {
    let own = choices.downgrade();
    Themes::new(
        choices.read(cx).settings().theme,
        move |theme, window, cx| {
            if let Some(choices) = own.upgrade() {
                choose_theme(&choices, theme, window, cx);
            }
        },
    )
}

fn services(choices: &Entity<Choices>, cx: &App) -> Services {
    let own = choices.downgrade();
    Services::new(
        choices.read(cx).settings().service_urls,
        move |chosen, cx| {
            // Without the choices, nobody can ask again.
            let _ = own.update(cx, |choices, cx| {
                choices.change(|settings| settings.service_urls = chosen, cx);
            });
        },
    )
}

/// Lets the screens go by what is chosen, now and after each change.
pub(crate) fn tell_screens(choices: &Entity<Choices>, cx: &mut App) {
    let tell = |choices: &Entity<Choices>, cx: &mut App| {
        sending(choices.read(cx).settings()).set(cx);
        reading(choices.read(cx).settings()).set(cx);
        themes(choices, cx).set(cx);
        services(choices, cx).set(cx);
    };
    tell(choices, cx);
    cx.observe(choices, move |choices, cx| tell(&choices, cx))
        .detach();
}

const fn page_of(page: SettingsPage) -> AppPage {
    match page {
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
                // They are behind the list of workspaces.
                Asked::OpenSettings if is_open && settings.read(cx).is_at_list() => {
                    shell.update(cx, |shell, cx| shell.uncover(cx));
                }
                Asked::ToggleSettings
                | Asked::OpenSettings
                | Asked::AgentProfiles
                | Asked::DaemonSettings
                | Asked::TerminalProfiles => {
                    settings.update(cx, |settings, cx| {
                        settings.start_over(cx);
                        let page = match asked {
                            Asked::AgentProfiles => Some(HostPage::AgentProfiles),
                            Asked::TerminalProfiles => Some(HostPage::Terminals),
                            Asked::DaemonSettings => Some(HostPage::Daemon),
                            _ => None,
                        };
                        if let Some(page) = page {
                            settings.open(Page::Host(page), cx);
                        }
                    });
                    let settings = settings.clone().into();
                    shell.update(cx, |shell, cx| shell.show_in_front(settings, window, cx));
                }
                // Others hear it.
                _ => {}
            }
        })
        .detach();
    let settings = screen.clone();
    window
        .subscribe(
            shell,
            cx,
            move |shell, wanted: &SettingsWanted, window, cx| {
                settings.update(cx, |settings, cx| {
                    settings.start_over(cx);
                    settings.open(Page::App(page_of(wanted.0)), cx);
                });
                let settings = settings.clone().into();
                shell.update(cx, |shell, cx| shell.show_in_front(settings, window, cx));
            },
        )
        .detach();
    let settings = screen.clone();
    window
        .subscribe(shell, cx, move |_, wanted: &ProviderWanted, window, cx| {
            settings.update(cx, |settings, cx| {
                settings.show_provider(wanted.0.clone(), window, cx);
            });
        })
        .detach();
    let follower = shell.downgrade();
    cx.observe(&screen, move |screen, cx| {
        let is_at_list = screen.read(cx).is_at_list();
        // Without a shell nothing is in front.
        let _ = follower.update(cx, |shell, cx| shell.set_front_at_start(is_at_list, cx));
    })
    .detach();
    let shell = shell.downgrade();
    window
        .subscribe(&screen, cx, move |_, leave: &Leave, window, cx| {
            // Without a shell there is nothing to go back to.
            let _ = shell.update(cx, |shell, cx| match leave {
                Leave::ToWorkspace => shell.leave_front(window, cx),
                Leave::ToList => shell.go_to_list(window, cx),
            });
        })
        .detach();
    screen
}
