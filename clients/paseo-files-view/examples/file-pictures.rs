//! Draws the files that are open as `compare/file-pictures.ts` shows them in the original, without
//! opening a window.
//!
//!   cargo run -p paseo-files-view --example file-pictures -- <folder> [part of a name]

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use std::{env, fs};

use gpui::prelude::*;
use gpui::{App, Context, Entity, FocusHandle, Subscription, Task, Window, div, point, px, size};
use paseo_content::links::{PicturePlace, picture_place};
use paseo_files::draft::{Contents, NotRead, NotWritten, Version, Write};
use paseo_files::{Content, Reader};
use paseo_files_view::{Bytes, Disk, FileEvent, FileState, FileView, Location};
use paseo_ui::content::{Choices, Picture};
use paseo_ui::driver::{self, Step, picture_after};
use paseo_ui::font;
use paseo_ui::theme::{ActiveTheme, Preference};

const WORKSPACE: &str = "/w";
const VERSION: Version = Version {
    modified_at: String::new(),
    revision: None,
};

/// Keeps nothing, and somebody else has always written `conflict.rs` meanwhile.
struct Stand {
    bytes: Arc<[u8]>,
    was_changed: bool,
}

impl Disk for Stand {
    fn read(&self, _: &mut App) -> Task<Result<Contents, NotRead>> {
        Task::ready(Ok(Contents {
            bytes: self.bytes.clone(),
            version: VERSION,
        }))
    }

    fn write(&self, _: Write, _: &mut App) -> Task<Result<Version, NotWritten>> {
        Task::ready(match self.was_changed {
            true => Err(NotWritten::Changed),
            false => Ok(VERSION),
        })
    }
}

struct Page {
    file: Entity<FileView>,
    /// Something else that takes the keys.
    around: FocusHandle,
    _subscription: Subscription,
}

impl Page {
    fn new(folder: PathBuf, name: &str, has_vim_keys: bool, cx: &mut Context<Self>) -> Self {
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
        let disk = Rc::new(Stand {
            bytes: bytes.clone(),
            was_changed: name == "conflict.rs",
        });
        let file = cx.new(|cx| {
            let file = FileView::new(location, choices, Reader::Computer);
            match content {
                Content::Text => file.editable(disk, cx),
                _ => file,
            }
        });
        let subscription = cx.subscribe(&file, move |page, _, event: &FileEvent, cx| {
            if let FileEvent::Wanted(source) = event {
                page.show_picture(&folder, source, cx);
            }
        });
        let state = FileState::Found {
            content,
            // As it is in the end.
            size: match name {
                "conflict.rs" => 10,
                "edit.rs" => 81,
                _ => bytes.len() as u64,
            },
            bytes: Bytes::Read(bytes),
        };
        file.update(cx, |file, cx| {
            file.set_vim_keys(has_vim_keys, cx);
            file.tell(state, cx);
        });
        Self {
            file,
            around: cx.focus_handle(),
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
            .track_focus(&self.around)
            .bg(cx.theme().colors.surface0)
            .font_family(font::interface(cx))
            .child(pane.child(self.file.clone()))
    }
}

/// The file, and what is done with it. Those that begin with `vim` have Vim's keys on.
fn cases() -> Vec<(&'static str, &'static str, Vec<Step>)> {
    let at = |x, y| point(px(x), px(y));
    let pause = Step::Wait(Duration::from_millis(300));
    let source = Step::Click(at(838., 89.), 1);
    let text = Step::Click(at(600., 436.), 1);
    let blink = Step::Wait(Duration::from_millis(100));
    // The middle of the picture, and the button that makes it larger.
    let hover = Step::MoveTo(at(600., 436.));
    let larger = Step::Click(at(817., 95.), 1);
    let find = |text| {
        vec![
            Step::Click(at(450., 133.), 1),
            Step::Press("ctrl-f"),
            Step::Write(text),
        ]
    };
    let vim = |steps: &[Step]| {
        let start = [Step::Click(at(450., 133.), 1)];
        let steps = start.iter().chain(steps).copied();
        steps.chain([blink; 4]).collect::<Vec<_>>()
    };
    let enter = Step::Press("enter");
    let write = |code| {
        let keys = [
            text,
            Step::Press("ctrl-home"),
            Step::Write(code),
            Step::Press("left"),
        ];
        let blinks = [blink; 4];
        keys.into_iter().chain(blinks).collect()
    };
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
        // The caret blinks, and is seen again after so long.
        (
            "end",
            "long.rs",
            vec![text, Step::Press("ctrl-end"), blink, blink, blink, blink],
        ),
        (
            "edit",
            "edit.rs",
            vec![
                text,
                Step::Press("ctrl-home"),
                Step::Write("// Typed."),
                Step::Press("enter"),
                Step::Write("use a::b;"),
                Step::Press("enter down shift-down shift-right"),
                blink,
                blink,
                blink,
                blink,
            ],
        ),
        ("brackets", "edit.rs", write("call(b);")),
        ("brackets-wrong", "edit.rs", write("call(b];")),
        (
            "conflict",
            "conflict.rs",
            vec![
                text,
                Step::Press("ctrl-home"),
                Step::Write("// Typed."),
                blink,
                blink,
                blink,
                blink,
            ],
        ),
        ("find", "long.rs", find("value_4")),
        (
            "go-to-line",
            "long.rs",
            vec![
                Step::Click(at(450., 133.), 1),
                Step::Press("ctrl-alt-g"),
                pause,
            ],
        ),
        (
            "go-to-line-twice",
            "long.rs",
            vec![
                Step::Click(at(450., 133.), 1),
                Step::Press("ctrl-alt-g"),
                Step::Click(at(450., 168.), 1),
                Step::Press("ctrl-alt-g"),
                pause,
            ],
        ),
        ("find-pieces", "long.rs", find(" = \"t")),
        (
            "replace",
            "long.rs",
            [
                find("value_4"),
                vec![
                    Step::Click(at(545., 136.), 1),
                    Step::Click(at(600., 168.), 1),
                    Step::Write("other"),
                ],
            ]
            .concat(),
        ),
        ("vim", "long.rs", vim(&[Step::Write("jj3w")])),
        ("vim-pending", "long.rs", vim(&[Step::Write("jj3w2d")])),
        ("vim-replace", "long.rs", vim(&[Step::Write("jj3wRab")])),
        ("vim-insert", "long.rs", vim(&[Step::Write("jj3wi")])),
        ("vim-visual", "long.rs", vim(&[Step::Write("jj3wvje")])),
        ("vim-lines", "long.rs", vim(&[Step::Write("jjVj")])),
        ("vim-line-end", "long.rs", vim(&[Step::Write("4j")])),
        ("vim-search", "long.rs", vim(&[Step::Write("/value_4")])),
        (
            "vim-searched",
            "long.rs",
            vim(&[Step::Write("/value_4"), enter]),
        ),
        ("vim-command", "long.rs", vim(&[Step::Write(":s/a/b/g")])),
        ("vim-said", "long.rs", vim(&[Step::Write(":what"), enter])),
        (
            "vim-said-long",
            "long.rs",
            vim(&[Step::Write("yyjyy:reg"), enter]),
        ),
        ("vim-recording", "long.rs", vim(&[Step::Write("qa")])),
        (
            "vim-asked",
            "long.rs",
            vim(&[Step::Write(":%s/value/other/gc"), enter]),
        ),
        (
            "vim-left",
            "long.rs",
            vim(&[Step::Write("jj3w"), Step::Click(at(100., 400.), 1)]),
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
    for theme in driver::themes() {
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
            // In small parts, because one that starts another only does so at the end of a part.
            steps.extend([Step::Wait(Duration::from_millis(100)); 10]);
            let picture = format!("file-{case}-{theme:?}-port.png").to_lowercase();
            let repo = folder.join("repo");
            picture_after(
                &steps,
                &folder.join(picture),
                area,
                Preference::Always(theme),
                |_, cx| {
                    font::choose(&["Liberation Sans".into()], &["Liberation Mono".into()], cx);
                    Page::new(repo.clone(), name, case.starts_with("vim"), cx)
                },
            );
        }
    }
}
