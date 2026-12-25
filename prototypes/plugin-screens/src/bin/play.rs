//! Uses a plugin step by step and takes pictures, to compare them with the original's.
//!
//!   play <bundle> <<kind>:<id> | composer | chat> <folder> [<answers>.json] <steps>...
//!
//! Steps: `click:<name>`, `over:<name>`, `type:<text>`, `key:<key>`, `away`, `wait:<ms>`, `shot:<name>`,
//! and for a chat `tasks:<how many are done>`.
//! A picture is what `import` of ImageMagick sees on the whole screen, so give it a screen of its own with Xvfb, 1200 wide.
//! Without a window manager, GPUI puts a window 2 pixels from its left edge.

use std::cmp::Ordering;
use std::path::PathBuf;
use std::process::Command;

use gpui::prelude::*;
use gpui::{AsyncApp, Bounds, WindowBounds, WindowOptions, px, size};
use paseo_ui::device::Device;
use paseo_ui::shell;
use paseo_ui::theme::{Preference, ThemeName};
use plugin_screens::chat::{Chat, Progress, Row};
use plugin_screens::desk::{Desk, Place};
use plugin_screens::hands::Hands;
use plugin_screens::tree::Kind;
use serde_json::json;

fn main() {
    let mut arguments = std::env::args().skip(1).peekable();
    let read = |file: String| std::fs::read_to_string(file).expect("a file that can be read");
    let bundle = read(arguments.next().expect("a plugin's bundle"));
    let place = Place::read(&arguments.next().expect("a place"));
    let folder = PathBuf::from(arguments.next().expect("a folder"));
    let answers = arguments.next_if(|next| next.ends_with(".json")).map(read);
    let answers = answers.map(|text| serde_json::from_str(&text).expect("answers in JSON"));
    let steps: Vec<_> = arguments.collect();
    std::fs::create_dir_all(&folder).expect("a place for the pictures");

    gpui_platform::application().run(move |cx| {
        shell::init(Preference::Always(ThemeName::Dark), Device::forgetful(), cx);
        let bounds = Bounds::new(Default::default(), size(px(1100.), px(800.)));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let answers = answers.unwrap_or_default();
        let window = cx.open_window(options, |window, cx| {
            cx.new(|cx| Desk::new(bundle, place, answers, window, cx))
        });
        cx.spawn(async move |cx: &mut AsyncApp| {
            let window = window.await.expect("a window");
            let mut hands = Hands::new(window, cx.clone());
            hands.wait(500).await;
            for step in steps {
                take(&mut hands, &step, &folder).await;
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The same as in `steps/timeline-items.mjs`.
fn show_tasks(chat: &mut Chat, done: usize, cx: &mut gpui::Context<Chat>) {
    let texts = [
        "Read the code",
        "Change the parser, and explain in the description why the old way of reading it lost lines",
        "Run the tests",
    ];
    let progress = |at: usize| match at.cmp(&done) {
        Ordering::Less => Progress::Completed,
        Ordering::Equal => Progress::InProgress,
        Ordering::Greater => Progress::Pending,
    };
    let tasks = texts.iter().enumerate();
    let row = Row::Tasks {
        tasks: tasks
            .map(|(at, text)| ((*text).into(), progress(at)))
            .collect(),
        is_running: done < texts.len(),
    };
    if chat.is_empty() {
        chat.push(
            Row::Prompt("Hold a running shell tool call for 4000ms".into()),
            cx,
        );
        chat.push(row, cx);
    } else {
        chat.change(1, |before| *before = row, cx);
    }
}

async fn take(hands: &mut Hands, step: &str, folder: &std::path::Path) {
    let (what, with) = step.split_once(':').unwrap_or((step, ""));
    match what {
        "click" => {
            hands.click(with).await;
            hands.wait(100).await;
        }
        "over" => {
            let place = hands.find(with).await;
            hands.move_to(place.center());
        }
        "type" => {
            for letter in with.chars() {
                hands.key(&letter.to_string());
            }
        }
        "key" => hands.key(with),
        "away" => hands.leave(),
        "wait" => hands.wait(with.parse().expect("milliseconds")).await,
        "tasks" => {
            let done: usize = with.parse().expect("a number");
            hands.desk(|desk, _, cx| desk.chat.update(cx, |chat, cx| show_tasks(chat, done, cx)));
        }
        "shot" => {
            hands.wait(500).await;
            let picture = folder.join(format!("{with}.png"));
            let taken = Command::new("import")
                .args(["-window", "root", "-crop", "1100x800+2+0", "+repage"])
                .arg(&picture)
                .status();
            assert!(taken.expect("ImageMagick").success(), "no picture");
            let boxes = hands.plugin(|plugin| {
                let places = plugin.places.as_ref().expect("it is watched").borrow();
                let mut nodes: Vec<_> = plugin.tree.nodes().collect();
                nodes.sort_by_key(|(id, _)| id.0);
                let boxes = nodes.into_iter().filter_map(|(id, node)| {
                    let place = places.get(&id)?;
                    let text = matches!(node.kind, Some(Kind::Text(_)));
                    let mut all = json!({ "box": [
                        f32::from(place.origin.x), f32::from(place.origin.y),
                        f32::from(place.size.width), f32::from(place.size.height),
                    ] });
                    if text {
                        all["text"] = plugin.tree.words(id).into();
                    }
                    Some(format!("{all}\n"))
                });
                boxes.collect::<String>()
            });
            std::fs::write(folder.join(format!("{with}.json")), boxes).expect("a place for it");
        }
        _ => panic!("there is no step {what}"),
    }
}
