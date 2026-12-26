//! The menus for help in the sidebar, and the report about the app over its window.

use gpui::prelude::*;
use gpui::{App, Entity, WeakEntity, Window};
use paseo_help_view::{Diagnostics, HelpButton, Wish, names};
use paseo_settings_view::Choices;
use paseo_shortcuts::Action;
use paseo_ui::shell::{Asked, Menus, Shell};
use paseo_ui::shortcuts;

use crate::daemon::{Daemons, report};

/// Puts the menus into the sidebar, and opens the report when the user asks for it.
pub(crate) fn follow(
    shell: &Entity<Shell>,
    choices: &Entity<Choices>,
    daemons: &Entity<Daemons>,
    window: &mut Window,
    cx: &mut App,
) {
    let footer = cx.new(HelpButton::in_footer);
    let rest = cx.new(HelpButton::in_full_footer);
    let phone = cx.new(HelpButton::on_phone);
    let menus = Menus {
        help: Some(footer.clone().into()),
        rest: Some(HelpButton::rest_of_footer(&rest)),
        more: Some(phone.clone().into()),
    };
    shell.update(cx, |shell, cx| shell.show_menus(menus, cx));

    for button in [footer, rest, phone] {
        hear(shell.downgrade(), &button, daemons.clone(), window, cx);
        show_hosts(&button, daemons, cx);
        show_usage(&button, choices, cx);
        // The shell keeps the buttons.
        let button = button.downgrade();
        let shown = button.clone();
        cx.observe(daemons, move |daemons, cx| {
            if let Some(button) = shown.upgrade() {
                show_hosts(&button, &daemons, cx);
            }
        })
        .detach();
        cx.observe(choices, move |choices, cx| {
            if let Some(button) = button.upgrade() {
                show_usage(&button, &choices, cx);
            }
        })
        .detach();
    }

    let daemons = daemons.clone();
    window
        .subscribe(shell, cx, move |shell, asked: &Asked, window, cx| {
            if *asked == Asked::Diagnostics {
                open_report(&shell, &daemons, window, cx);
            }
        })
        .detach();
}

fn hear(
    shell: WeakEntity<Shell>,
    button: &Entity<HelpButton>,
    daemons: Entity<Daemons>,
    window: &mut Window,
    cx: &mut App,
) {
    window
        .subscribe(button, cx, move |_, wish, window, cx| match wish {
            Wish::Diagnostics => {
                if let Some(shell) = shell.upgrade() {
                    open_report(&shell, &daemons, window, cx);
                }
            }
            Wish::AddProject => {
                let _ = shell.update(cx, |_, cx| cx.emit(Asked::AddProject));
            }
            Wish::Settings => {
                let _ = shell.update(cx, |_, cx| cx.emit(Asked::OpenSettings));
            }
            Wish::Shortcuts => {
                // Without the shell there is nothing left to show them in.
                let _ = shell.update(cx, |shell, cx| shell.toggle_shortcuts(window, cx));
            }
            Wish::Archived => {
                shortcuts::run(Action::ShowArchived, window, cx);
            }
            Wish::Usage => {
                let _ = shell.update(cx, |_, cx| cx.emit(Asked::Usage));
            }
            // There is nothing yet that could open.
            Wish::Hosts | Wish::Schedules => {}
        })
        .detach();
}

fn show_hosts(button: &Entity<HelpButton>, daemons: &Entity<Daemons>, cx: &mut App) {
    let hosts = daemons.read(cx).versions(cx);
    button.update(cx, |button, cx| button.show_hosts(hosts, cx));
}

fn show_usage(button: &Entity<HelpButton>, choices: &Entity<Choices>, cx: &mut App) {
    let has_usage = choices.read(cx).settings().sidebar_footer.shows_usage();
    button.update(cx, |button, cx| button.show_usage(has_usage, cx));
}

fn open_report(
    shell: &Entity<Shell>,
    daemons: &Entity<Daemons>,
    window: &mut Window,
    cx: &mut App,
) {
    let collect = report::collect(daemons);
    let report = cx.new(|cx| Diagnostics::new(collect, cx));
    shell.update(cx, |shell, cx| {
        shell.open_sheet(names::DIAGNOSTICS, report, window, cx);
    });
}
