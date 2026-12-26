//! Saves pictures of the menu with the archived agents of a workspace, with the names of those that
//! `archived-menu-pictures.ts` takes of Paseo. No window opens.
//!
//!   cargo run -p paseo-workspaces-view --example archived-menu-pictures -- <folder>

use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Empty, point, px, size};
use jiff::Zoned;
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::font;
use paseo_ui::icon::Icon;
use paseo_ui::shell::{Screen, Shell};
use paseo_ui::theme::{Preference, ThemeName};
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::Heading;
use paseo_workspaces_view::{Archived, ArchivedAgent, HeaderOffers, HeaderView, SwitcherView};

const HOUR: u64 = 60 * 60;
const AGENTS: [(&str, u64); 6] = [
    ("Fix the login", 5 * 60),
    (
        "A title that is so long that it has no room beside the time when it was archived",
        3 * HOUR,
    ),
    ("", 2 * 24 * HOUR),
    ("The fourth", 20 * 24 * HOUR),
    ("The fifth", 21 * 24 * HOUR),
    ("The sixth", 22 * 24 * HOUR),
];

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    let now = Zoned::now();
    let wait = Step::Wait(Duration::from_secs(1));
    let steps = [
        Step::Click(point(px(419.), px(17.)), 1),
        wait,
        // Paseo has one more item before it, which is still to come here.
        Step::MoveTo(point(px(516.), px(109.))),
        wait,
    ];
    for (name, count) in [("some", AGENTS.len()), ("none", 0)] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let agent = |(title, ago): &(&'static str, u64)| ArchivedAgent {
                id: (*title).to_owned(),
                title: Some((*title).into()),
                icon: Icon::Bot,
                archived_at: now.timestamp() - Duration::from_secs(*ago),
            };
            let archived = Archived::Agents(AGENTS[..count].iter().map(agent).collect());
            let now = now.clone();
            picture_after(
                &steps,
                &folder.join(format!("{name}-{theme:?}.png").to_lowercase()),
                size(px(1200.), px(800.)),
                Preference::Always(theme),
                |window, cx| {
                    font::choose(&["Liberation Sans".into()], &["Liberation Mono".into()], cx);
                    let switcher = cx.new(SwitcherView::new);
                    let header = cx.new(|cx| {
                        let mut header = HeaderView::new(switcher, cx);
                        let heading = Heading {
                            title: "main".into(),
                            project: Some("repo".into()),
                            folder: Some("/repo".into()),
                            branch: Some("main".into()),
                        };
                        header.show(Some(heading), HeaderOffers::default(), cx);
                        header.show_archived(Some(archived), move |_| now.clone(), cx);
                        header
                    });
                    let mut shell = Shell::new(window, cx);
                    shell.set_window_buttons(WindowButtons::Outside, cx);
                    let screen = Screen {
                        header: Some(header.into()),
                        actions: None,
                        body: cx.new(|_| Empty).into(),
                    };
                    shell.show(screen, cx);
                    shell.start(cx);
                    shell
                },
            );
        }
    }
}
