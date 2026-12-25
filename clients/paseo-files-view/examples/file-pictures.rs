//! Draws the files that are open as `compare/file-pictures.ts` shows them in the original, without
//! opening a window.
//!
//!   cargo run -p paseo-files-view --example file-pictures -- <folder> [part of a name]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use std::{env, fs};

use gpui::prelude::*;
use gpui::{Context, Entity, Subscription, Window, div, point, px, size};
use paseo_content::links::{PicturePlace, picture_place};
use paseo_files::{Content, Reader};
use paseo_files_view::{Bytes, FileEvent, FileState, FileView, Location};
use paseo_ui::content::{Choices, Picture};
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};

const WORKSPACE: &str = "/w";

struct Page {
    file: Entity<FileView>,
    _subscription: Subscription,
}

impl Page {
    fn new(folder: PathBuf, name: &str, cx: &mut Context<Self>) -> Self {
        let bytes: Arc<[u8]> = fs::read(folder.join(name)).expect("the file").into();
        let content = match name.rsplit('.').next() {
            Some("jpg" | "png" | "svg") => Content::Image,
            Some("bin") => Content::Binary,
            _ => Content::Text,
        };
        let location = Location {
            path: name.into(),
            workspace: Some(WORKSPACE.into()),
        };
        let choices = Choices {
            ui: "Liberation Sans".into(),
            mono: "Liberation Mono".into(),
            syntax: paseo_highlight::Theme::One,
        };
        let file = cx.new(|_| FileView::new(location, choices, Reader::Computer));
        let subscription = cx.subscribe(&file, move |page, _, event: &FileEvent, cx| {
            if let FileEvent::Wanted(source) = event {
                page.show_picture(&folder, source, cx);
            }
        });
        let state = FileState::Found {
            content,
            size: bytes.len() as u64,
            bytes: Bytes::Read(bytes),
        };
        file.update(cx, |file, cx| file.tell(state, cx));
        Self {
            file,
            _subscription: subscription,
        }
    }

    fn show_picture(&self, folder: &Path, source: &str, cx: &mut Context<Self>) {
        let bytes = match picture_place(source, None, Some(WORKSPACE)) {
            Some(PicturePlace::File { path, .. }) => fs::read(folder.join(path)).ok(),
            _ => None,
        };
        let picture = bytes.map_or(Picture::Unavailable, |bytes| {
            Picture::read(bytes, &cx.svg_renderer())
        });
        self.file
            .update(cx, |file, cx| file.set_picture(source, picture, cx));
    }
}

/// The pane where the original has it.
impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pane = div().absolute().left_0();
        let pane = if window.viewport_size().width < px(400.) {
            pane.top(px(156.5)).w(px(390.)).h(px(687.5))
        } else {
            pane.left(px(320.)).top(px(72.)).w(px(560.)).h(px(728.))
        };
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .font_family("Liberation Sans")
            .child(pane.child(self.file.clone()))
    }
}

/// The file, and what is done with it.
fn cases() -> Vec<(&'static str, &'static str, Vec<Step>)> {
    let at = |x, y| point(px(x), px(y));
    let pause = Step::Wait(Duration::from_millis(300));
    let source = Step::Click(at(838., 89.), 1);
    // The middle of the picture, and the button that makes it larger.
    let hover = Step::MoveTo(at(600., 436.));
    let larger = Step::Click(at(817., 95.), 1);
    vec![
        ("source", "long.rs", vec![]),
        ("markdown", "notes.md", vec![]),
        ("markdown-source", "notes.md", vec![source]),
        ("html", "page.html", vec![]),
        ("html-source", "page.html", vec![source]),
        ("empty", "empty.txt", vec![]),
        ("large", "large.txt", vec![]),
        ("binary", "data.bin", vec![]),
        ("photo", "photo.jpg", vec![]),
        ("tall", "tall.png", vec![]),
        ("icon", "icon.svg", vec![]),
        ("photo-hover", "photo.jpg", vec![hover]),
        (
            "photo-near",
            "photo.jpg",
            vec![hover, pause, larger, pause, larger],
        ),
        ("phone-source", "long.rs", vec![]),
        ("phone-markdown", "notes.md", vec![]),
        ("phone-photo", "photo.jpg", vec![]),
        ("phone-binary", "data.bin", vec![]),
    ]
}

fn main() {
    let mut arguments = env::args().skip(1);
    let folder: PathBuf = arguments.next().expect("a folder").into();
    let only = arguments.next().unwrap_or_default();
    for theme in [ThemeName::Light, ThemeName::Dark] {
        for (case, name, own) in cases() {
            if !case.contains(&only) {
                continue;
            }
            let area = match case.starts_with("phone") {
                true => size(px(390.), px(844.)),
                false => size(px(1200.), px(800.)),
            };
            let mut steps = vec![
                Step::MoveTo(point(px(100.), px(20.))),
                Step::Wait(Duration::from_secs(1)),
            ];
            steps.extend(own);
            steps.push(Step::Wait(Duration::from_secs(1)));
            let picture = format!("file-{case}-{theme:?}-port.png").to_lowercase();
            let repo = folder.join("repo");
            picture_after(
                &steps,
                &folder.join(picture),
                area,
                Preference::Always(theme),
                |_, cx| Page::new(repo.clone(), name, cx),
            );
        }
    }
}
