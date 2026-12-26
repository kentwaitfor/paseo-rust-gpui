//! Saves pictures of the button that opens a workspace in an editor, at the place that it has in Paseo.
//! `compare/editors-pictures.ts` saves the same of Paseo. No window opens.
//!
//!   cargo run -p paseo-editors-view --example editors-pictures -- <folder>

use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, point, px, size};
use paseo_editors::{Icon, Kind, Offer};
use paseo_editors_view::{OpenButton, Shown};
use paseo_references::Page;
use paseo_ui::driver::{Step, picture_after};

use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};

/// The font of the original on Linux without fonts of its own.
const UI: &str = "Liberation Sans";

struct Header(Entity<OpenButton>);

impl Render for Header {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let place = div().absolute().left(px(879.773)).top(px(4.5));
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .font_family(UI)
            .child(place.child(self.0.clone()))
    }
}

const fn offer(id: &'static str, label: &'static str, icon: Icon) -> Offer {
    Offer {
        id,
        label,
        kind: Kind::Editor,
        icon,
    }
}

const PROGRAMS: [Offer; 10] = [
    offer("cursor", "Cursor", Icon::Picture("cursor.png")),
    offer("trae", "Trae", Icon::Terminal),
    offer("vscode", "VS Code", Icon::Picture("vscode.png")),
    offer("zed", "Zed", Icon::Picture("zed.png")),
    offer(
        "antigravity",
        "Antigravity",
        Icon::Picture("antigravity.png"),
    ),
    offer(
        "android-studio",
        "Android Studio",
        Icon::Picture("android-studio.png"),
    ),
    offer("xcode", "Xcode", Icon::Picture("xcode.png")),
    offer("webstorm", "WebStorm", Icon::Picture("webstorm.png")),
    offer("finder", "Finder", Icon::Picture("finder.png")),
    offer("file-manager", "Files", Icon::Folder),
];

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    let second = |time| Step::Wait(Duration::from_secs(time));
    let to = |x: f32, y: f32| Step::MoveTo(point(px(x), px(y)));
    let press = Step::Click(point(px(920.), px(17.)), 1);
    let rest = to(600., 400.);
    for (name, steps, wanted) in [
        ("plain", vec![rest], None),
        ("hover", vec![to(893., 17.)], None),
        ("arrow-hover", vec![to(920., 17.)], None),
        ("open", vec![press], None),
        ("open-hover", vec![press, second(1), to(860., 136.)], None),
        ("wanted", vec![press], Some("github")),
        ("opening", vec![rest], None),
    ] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let file = folder.join(format!("{name}-{theme:?}-ours.png").to_lowercase());
            let mut steps = steps.clone();
            steps.push(second(1));
            let area = size(px(1200.), px(800.));
            picture_after(
                &steps,
                &file,
                area,
                Preference::Always(theme),
                move |_, cx| {
                    let shown = Shown {
                        programs: PROGRAMS.to_vec(),
                        page: Some(Page {
                            forge: "github".into(),
                            address: String::new(),
                        }),
                        wanted: wanted.map(str::to_owned),
                        file: None,
                    };
                    Header(cx.new(|cx| {
                        let mut button = OpenButton::new(cx);
                        button.show(shown, cx);
                        button.set_opening(name == "opening", cx);
                        button
                    }))
                },
            );
        }
    }
}
