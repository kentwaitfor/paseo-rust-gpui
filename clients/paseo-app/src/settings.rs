//! The settings of the app, over its window.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Entity, Window};
use paseo_screens::{Display, Reading, SendBehavior, SendKey, Sending, Shows, Themes};
use paseo_settings::{self as settings, Device, Settings};
use paseo_settings_view::{Choices, HostPage, Leave, Page, SettingsScreen, choose_theme};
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

/// Lets the screens go by what is chosen, now and after each change.
pub(crate) fn tell_screens(choices: &Entity<Choices>, cx: &mut App) {
    let tell = |choices: &Entity<Choices>, cx: &mut App| {
        sending(choices.read(cx).settings()).set(cx);
        reading(choices.read(cx).settings()).set(cx);
        themes(choices, cx).set(cx);
    };
    tell(choices, cx);
    cx.observe(choices, move |choices, cx| tell(&choices, cx))
        .detach();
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
                Asked::ToggleSettings | Asked::OpenSettings | Asked::TerminalProfiles => {
                    settings.update(cx, |settings, cx| {
                        settings.start_over(cx);
                        if matches!(asked, Asked::TerminalProfiles) {
                            settings.open(Page::Host(HostPage::Terminals), cx);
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
    let shell = shell.downgrade();
    window
        .subscribe(&screen, cx, move |_, _: &Leave, window, cx| {
            // Without a shell there is nothing to go back to.
            let _ = shell.update(cx, |shell, cx| shell.leave_front(window, cx));
        })
        .detach();
    screen
}
