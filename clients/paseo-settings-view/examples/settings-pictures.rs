//! Draws the settings that the original was measured with into a folder, without opening a window.
//!
//!   cargo run -p paseo-settings-view --example settings-pictures -- <folder> [<name>...]

#[path = "../tests/sample/mod.rs"]
#[allow(dead_code, reason = "the tests use the rest")]
mod sample;

use std::path::PathBuf;
use std::time::Duration;

use gpui::{Pixels, Point, point, px, size};
use paseo_settings::project::ScriptId;
use paseo_settings_view::{AppPage, HostPage, LocalHost, Page, names};
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::names::Name;
use paseo_ui::theme::{Preference, ThemeName};
use sample::local::Fake;
use sample::{Place, keys, looks, shell, way};

/// Where the original has it in a window of this size.
fn place(name: &Name, size: [f32; 2]) -> Point<Pixels> {
    // It has no name there.
    if *name == names::CHOOSE_SKILLS {
        return match size {
            [1200., _] => point(px(1021.), px(419.)),
            _ => point(px(282.), px(407.)),
        };
    }
    // The words in the row of a script have a name only here.
    let name = match name.as_str().rsplit_once("text-dev") {
        Some(_) => names::script(ScriptId(0)),
        None => name.clone(),
    };
    let mut looks = looks().into_iter().filter(|look| look.size == size);
    let place = looks.find_map(|look| look.places.get(name.as_str()).cloned());
    let place = place.unwrap_or_else(|| panic!("{} is measured", name.as_str()));
    let [x, y, _, height]: Place = serde_json::from_value(place).expect("four numbers");
    point(px(x + 20.), px(y + height / 2.))
}

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    let only: Vec<_> = std::env::args().skip(2).collect();
    let is_wanted = |look: &sample::Look| only.is_empty() || only.contains(&look.name);
    for look in looks().into_iter().filter(is_wanted) {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let file = folder.join(format!("{}-{theme:?}.png", look.name).to_lowercase());
            let size = size(px(look.size[0]), px(look.size[1]));
            let wait = || Step::Wait(Duration::from_secs(1));
            let presses = way(&look.name)
                .into_iter()
                .map(|name| place(&name, look.size));
            let steps: Vec<_> = presses
                .flat_map(|place| [wait(), Step::Click(place, 1)])
                .chain(keys(&look.name).iter().map(|key| Step::Press(key)))
                .chain([wait()])
                .collect();
            let theme = Preference::Always(theme);
            picture_after(&steps, &file, size, theme, |window, cx| {
                let (shell, app) = shell(window, cx);
                if let Some(page) = look.page() {
                    app.screen.update(cx, |screen, cx| screen.open(page, cx));
                }
                shell
            });
        }
    }
    if !only.is_empty() {
        return;
    }
    for (kind, window) in [("wide", (1200., 1100.)), ("phone", (390., 1400.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let file = folder.join(format!("local-daemon-{kind}-{theme:?}.png").to_lowercase());
            let window = size(px(window.0), px(window.1));
            let steps = [Step::Wait(Duration::from_secs(1))];
            let theme = Preference::Always(theme);
            picture_after(&steps, &file, window, theme, |window, cx| {
                let (shell, app) = shell(window, cx);
                app.screen.update(cx, |screen, cx| {
                    let daemon = Fake::new(true);
                    daemon.found.borrow_mut().version = Some("0.1.0".into());
                    let host = LocalHost::Is(daemon.host.clone());
                    screen.set_local_daemon(Some(daemon), host, cx);
                    screen.open(Page::Host(HostPage::Daemon), cx);
                });
                shell
            });
        }
    }
    // The original was not measured with these.
    for (kind, window) in [("wide", (1200., 900.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let window = size(px(window.0), px(window.1));
            for page in ["hosts", "host"] {
                let file = folder.join(format!("{page}-{kind}-{theme:?}.png").to_lowercase());
                let theme = Preference::Always(theme);
                let open = |window: &mut gpui::Window, cx: &mut gpui::Context<_>| {
                    let (shell, app) = shell(window, cx);
                    let page = Page::App(AppPage::Hosts);
                    app.screen.update(cx, |screen, cx| screen.open(page, cx));
                    shell
                };
                let wait = || Step::Wait(Duration::from_secs(1));
                // On the first host.
                let host = point(window.width / 2., px(170.));
                let steps = match page {
                    "host" => vec![wait(), Step::Click(host, 1), wait()],
                    _ => vec![wait()],
                };
                picture_after(&steps, &file, window, theme, open);
            }
        }
    }
}
