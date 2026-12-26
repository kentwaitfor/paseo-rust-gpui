//! Saves pictures of the page of a new tab, with the names of those that `new-tab-pictures.ts` takes
//! of Paseo. No window opens.
//!
//!   cargo run -p paseo-new-tab-view --example new-tab-pictures -- <folder>

use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, point, px, size};
use jiff::Zoned;
use paseo_new_tab_view::{NewTabView, Offer, Profile};
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::font;
use paseo_ui::icon::Icon;
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};
use paseo_workspaces::Surroundings;
use paseo_workspaces_view::ArchivedAgent;

const MINUTE: u64 = 60;
const ARCHIVED: [(&str, u64); 4] = [
    ("Fix the login", 5 * MINUTE),
    (
        "A title that is so long that it has no room beside the time when it was archived",
        3 * 60 * MINUTE,
    ),
    ("", 2 * 24 * 60 * MINUTE),
    ("The fourth", 20 * 24 * 60 * MINUTE),
];
/// With the provider whose icon it has.
const PROFILES: [(&str, Option<&str>); 2] = [("htop", None), ("Claude Code", Some("claude"))];

struct Page(Entity<NewTabView>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().size_full().bg(cx.theme().colors.surface0);
        page.font_family(font::interface(cx)).child(self.0.clone())
    }
}

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    let now = Zoned::now();
    let (wide, low) = ((880., 728.), (580., 348.));
    let wait = Step::Wait(Duration::from_secs(1));
    let point_at = |x: f32, y: f32| Step::MoveTo(point(px(x), px(y)));
    let looks = [
        ("plain", wide, 0, 0, wait),
        ("all", wide, 4, 2, wait),
        ("two", wide, 2, 2, Step::Press("up")),
        ("low", low, 4, 2, wait),
        ("hovered", wide, 4, 2, point_at(605., 418.)),
        ("pencil", wide, 4, 2, point_at(622., 270.)),
    ];
    for (name, area, archived, profiles, step) in looks {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let agent = |(number, (title, ago)): (usize, &(&'static str, u64))| ArchivedAgent {
                id: number.to_string(),
                title: Some((*title).into()),
                icon: Icon::Bot,
                archived_at: now.timestamp() - Duration::from_secs(*ago),
            };
            let offer = Offer {
                around: Surroundings {
                    is_repository: true,
                    ..Surroundings::default()
                },
                profiles: Vec::from_iter(PROFILES[..profiles].iter().map(|(name, icon)| Profile {
                    id: (*name).into(),
                    name: (*name).into(),
                    icon: icon.map(Icon::of_provider),
                })),
                archived: ARCHIVED[..archived].iter().enumerate().map(agent).collect(),
                ..Offer::default()
            };
            let now = now.clone();
            picture_after(
                &[wait, step, wait],
                &folder.join(format!("{name}-{theme:?}.png").to_lowercase()),
                size(px(area.0), px(area.1)),
                Preference::Always(theme),
                |window, cx| {
                    font::choose(&["Liberation Sans".into()], &["Liberation Mono".into()], cx);
                    let view = cx.new(|cx| NewTabView::new(move |_| now.clone(), cx));
                    view.update(cx, |view, cx| {
                        view.offer(offer, cx);
                        view.focus(window, cx);
                    });
                    Page(view)
                },
            );
        }
    }
}
