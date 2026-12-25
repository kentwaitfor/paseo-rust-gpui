//! Measures what a plugin costs, in a real window. `tools/measure.mjs` starts it.
//!
//!   measure <probe.js> <folder of bundles> <answers of the plugins' servers>.json

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui::prelude::*;
use gpui::{AsyncApp, Bounds, ClipboardItem, QuitMode, WindowBounds, WindowOptions, px, size};
use paseo_ui::device::Device;
use paseo_ui::shell;
use paseo_ui::theme::{Preference, ThemeName};
use plugin_screens::chat::{Chat, Progress, Row};
use plugin_screens::desk::{self, BUTTON, Desk, Place};
use plugin_screens::engine::{Ask, Engine, Tell};
use plugin_screens::hands::Hands;
use plugin_screens::plugin::Kept;
use plugin_screens::timed::{Frame, Frames};
use serde_json::{Map, Value};

const CLICKS: usize = 60;
const STREAMED: Duration = Duration::from_secs(6);
/// Of what the four plugins here are called.
const PLUGINS: [(&str, &str, &str); 4] = [
    ("composer-controls-example", "addComposerItem", ""),
    ("modal-ui-example", "addScreen", "main"),
    ("pi-tasks-timeline", "", ""),
    ("skills", "addWorkspacePanel", "skills"),
];

fn main() {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let [probe, bundles, answers] = &arguments[..] else {
        panic!("measure <probe.js> <folder of bundles> <answers>.json");
    };
    let read = |file: &Path| std::fs::read_to_string(file).expect("a file that can be read");
    let probe = read(probe.as_ref());
    let bundles = PLUGINS.map(|(name, ..)| read(&Path::new(bundles).join(format!("{name}.js"))));
    let answers: Map<String, Value> =
        serde_json::from_str(&read(answers.as_ref())).expect("answers in JSON");

    gpui_platform::application().run(move |cx| {
        shell::init(Preference::Always(ThemeName::Dark), Device::forgetful(), cx);
        cx.set_quit_mode(QuitMode::Explicit);
        cx.spawn(async move |cx: &mut AsyncApp| {
            // `ONLY` names one of them.
            let only = std::env::var("ONLY").ok();
            let wants = |part: &str| only.as_deref().is_none_or(|only| only == part);
            if wants("clicks") {
                clicks(&probe, cx).await;
            }
            if wants("typing") {
                typing(&probe, cx).await;
            }
            if wants("loops") {
                loops(&probe, cx).await;
            }
            if wants("streaming") {
                streaming(&bundles[2], cx).await;
            }
            if wants("memory") {
                memory(&bundles, &answers, cx).await;
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

async fn open(bundle: &str, place: Place, cx: &mut AsyncApp) -> Hands {
    let bundle = bundle.to_owned();
    let window = cx.update(|cx| {
        let bounds = Bounds::centered(None, size(px(1100.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // Otherwise a window that is not in front gets only 30 frames a second.
            inactive_frame_interval: None,
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| Desk::new(bundle, place, Map::new(), window, cx))
        })
    });
    let window = window.await.expect("a window");
    Hands::new(window, cx.clone())
}

fn close(mut hands: Hands) {
    hands.desk(|_, window, _| window.remove_window());
}

fn probe_place() -> Place {
    Place::read("addScreen:main")
}

fn watch(hands: &mut Hands) -> Frames {
    let frames = Frames::default();
    let seen = frames.clone();
    hands.desk(|desk, _, cx| {
        desk.frames = Some(seen);
        cx.notify();
    });
    frames
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.
}

/// The middle one, and the one that 95 of 100 stay below.
fn middle_and_95(times: impl IntoIterator<Item = Duration>) -> String {
    let mut times: Vec<_> = times.into_iter().collect();
    if times.is_empty() {
        return "nothing measured".into();
    }
    times.sort();
    let at = |part: f64| milliseconds(times[((times.len() - 1) as f64 * part).round() as usize]);
    format!("{:6.2} ms, 95 %: {:6.2} ms", at(0.5), at(0.95))
}

/// The first frame that begins after something.
async fn frame_after(hands: &Hands, frames: &Frames, after: Instant) -> Frame {
    loop {
        let found = frames
            .borrow()
            .iter()
            .find(|frame| frame.begun >= after)
            .copied();
        if let Some(frame) = found {
            return frame;
        }
        hands.wait(1).await;
    }
}

/// Clicks on a button of the plugin, and on one of the app that does the same.
async fn clicks(probe: &str, cx: &mut AsyncApp) {
    let mut hands = open(probe, probe_place(), cx).await;
    let place = hands.find("Count").await.center();
    let frames = watch(&mut hands);
    hands.wait(500).await;
    println!("\nCLICKS, {CLICKS} each, the middle one and the slowest but 5 %");
    for (who, at) in [
        ("the app's own button", BUTTON),
        ("the plugin's button", place),
    ] {
        let is_plugin = at == place;
        hands.move_to(at);
        let mut parts: Vec<(&str, Vec<Duration>)> = Vec::new();
        for click in 0..CLICKS {
            // So that clicks fall anywhere between two frames.
            hands.wait(90 + (click as u64 * 7) % 17).await;
            hands.press(at);
            hands.wait(20).await;
            frames.borrow_mut().clear();
            let clicked = Instant::now();
            hands.release(at);
            let taken = Instant::now();
            let mut times = Vec::new();
            let ready = if is_plugin {
                let answered = loop {
                    let answer = hands.desk(|desk, _, cx| {
                        desk.plugin.update(cx, |plugin, _| plugin.answered.take())
                    });
                    match answer {
                        Some(answer) => break answer,
                        None => hands.wait(1).await,
                    }
                };
                let handled = answered.handled;
                times.push(("input", answered.sent - clicked));
                times.push(("to the plugin's thread", handled.begun - answered.sent));
                times.push(("JavaScript", handled.done - handled.begun));
                times.push(("back to the window", answered.heard - handled.done));
                answered.heard
            } else {
                times.push(("input", taken - clicked));
                clicked
            };
            // The commit asked for the frame a moment before `heard`.
            let frame = frame_after(
                &hands,
                &frames,
                clicked.max(ready - Duration::from_millis(1)),
            )
            .await;
            times.push((
                "waiting for the frame",
                frame.begun.saturating_duration_since(ready),
            ));
            times.push(("layout", frame.placed - frame.begun));
            times.push(("drawing", frame.done - frame.placed));
            times.push(("graphics card, or the processor", frame.shown - frame.done));
            times.push(("ALL", frame.shown - clicked));
            for (at, (part, time)) in times.into_iter().enumerate() {
                if parts.len() <= at {
                    parts.push((part, Vec::new()));
                }
                parts[at].1.push(time);
            }
        }
        println!("  {who}");
        for (part, times) in parts {
            println!("    {part:32} {}", middle_and_95(times));
        }
    }
    close(hands);
}

fn text_of(hands: &mut Hands, label: &str) -> String {
    hands.plugin_and_app(|plugin, cx| {
        let is_it = |node: &plugin_screens::tree::Node| match &node.kind {
            Some(plugin_screens::tree::Kind::Input(props, _)) => {
                props.label.as_deref() == Some(label)
            }
            _ => false,
        };
        let node = plugin.tree.nodes().find(|(_, node)| is_it(node));
        let (id, _) = node.expect("the field is there");
        match &plugin.kept[&id] {
            Kept::Field(kept) => kept.field.read(cx).text().to_owned(),
            _ => unreachable!("a field keeps a field"),
        }
    })
}

/// What a field makes of what is typed.
type Change<'a> = &'a dyn Fn(&str) -> String;

async fn typing(probe: &str, cx: &mut AsyncApp) {
    const TEXT: &str = "the quick brown fox jumps over 13 lazy dogs and 7 cats, ";
    println!("\nTYPING, 280 letters each");
    let mut hands = open(probe, probe_place(), cx).await;
    let digits = |text: &str| {
        text.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
    };
    let upper = |text: &str| text.to_uppercase();
    let same = |text: &str| text.to_owned();
    let cases: [(&str, u64, Change); 6] = [
        ("Plain", 0, &same),
        ("Plain", 5, &same),
        ("Capitals", 0, &upper),
        ("Capitals", 5, &upper),
        ("Digits", 5, &digits),
        ("Busy", 5, &same),
    ];
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    for (label, pause, change) in cases {
        // The text before may have moved the field.
        hands.wait(200).await;
        hands.click(label).await;
        hands.key(&format!("{modifier}-a"));
        hands.key("backspace");
        hands.wait(200).await;
        let typed = TEXT.repeat(5);
        let start = Instant::now();
        let mut slowest = Duration::ZERO;
        for letter in typed.chars() {
            let pressed = Instant::now();
            hands.key(&letter.to_string());
            slowest = slowest.max(pressed.elapsed());
            if pause > 0 {
                hands.wait(pause).await;
            }
        }
        let took = start.elapsed();
        let wanted = change(&typed);
        let shown = format!("{label}: {wanted}");
        let right = settles(&mut hands, label, &wanted, &shown).await;
        println!(
            "  {label:9} a letter every {:4.1} ms: {right}; the slowest key held the window for {:.1} ms",
            milliseconds(took) / typed.len() as f64,
            milliseconds(slowest),
        );
    }
    for (label, change) in [("Plain", &same as Change), ("Capitals", &upper)] {
        // The text before may have moved the field.
        hands.wait(200).await;
        hands.click(label).await;
        hands.key(&format!("{modifier}-a"));
        hands
            .cx
            .update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(TEXT.repeat(20))));
        hands.key(&format!("{modifier}-v"));
        let wanted = change(&TEXT.repeat(20));
        let shown = format!("{label}: {wanted}");
        let right = settles(&mut hands, label, &wanted, &shown).await;
        println!("  {label:9} pasted {} letters: {right}", wanted.len());
    }
    close(hands);
}

/// Whether the field and the plugin agree in the end, and how long after the last key.
async fn settles(hands: &mut Hands, label: &str, wanted: &str, shown: &str) -> String {
    let start = Instant::now();
    // The busy field needs 30 ms for each letter.
    while start.elapsed() < Duration::from_secs(12) {
        if text_of(hands, label) == wanted && hands.is_there(shown) {
            let after = milliseconds(start.elapsed());
            return format!("nothing lost, both sides agree after {after:.0} ms");
        }
        hands.wait(5).await;
    }
    let has = text_of(hands, label);
    format!(
        "WRONG, the field has {} of {} letters: {has:?}",
        has.len(),
        wanted.len()
    )
}

async fn loops(probe: &str, cx: &mut AsyncApp) {
    println!("\nPLUGINS THAT MISBEHAVE");
    for name in [
        "Loop in a click",
        "Loop in a render",
        "Loop of promises",
        "Slow pattern",
        "Fill the memory",
        "Fill the memory and hide it",
        "Never rest",
    ] {
        let mut hands = open(probe, probe_place(), cx).await;
        hands.find(name).await;
        let frames = watch(&mut hands);
        hands.wait(300).await;
        frames.borrow_mut().clear();
        hands.click(name).await;
        let start = Instant::now();
        let mut stopped = None;
        // Somebody goes on using the app: its button is pressed again and again.
        let mut slowest = Duration::ZERO;
        while stopped.is_none() && start.elapsed() < Duration::from_secs(4) {
            let pressed = Instant::now();
            hands.press(BUTTON);
            hands.release(BUTTON);
            frame_after(&hands, &frames, pressed).await;
            slowest = slowest.max(pressed.elapsed());
            stopped = hands.plugin(|plugin| plugin.stopped.clone());
        }
        let end = match stopped {
            Some(reason) => format!(
                "stopped after {:.2} s ({reason})",
                start.elapsed().as_secs_f32()
            ),
            None => {
                hands.click("Count").await;
                hands.wait(500).await;
                let answers = if hands.is_there("Counted 1") {
                    "still answers"
                } else {
                    "NO LONGER ANSWERS"
                };
                format!("not stopped, {answers}")
            }
        };
        println!(
            "  {name:28} {end}; the app's button answered within {:.0} ms",
            milliseconds(slowest)
        );
        close(hands);
    }
}

async fn streaming(bundle: &str, cx: &mut AsyncApp) {
    println!(
        "\nA CHAT OF 60 ROWS WITH 20 TASK CARDS, text comes every 16 ms and a card changes every 100 ms"
    );
    // Twice, because the first one also warms up.
    for (who, is_plugin) in [
        ("", true),
        ("the app draws the cards", false),
        ("the plugin draws the cards", true),
    ] {
        let mut hands = open(bundle, Place::Chat, cx).await;
        let loaded = Instant::now();
        while !hands.plugin(|plugin| plugin.is_loaded) && loaded.elapsed() < Duration::from_secs(5)
        {
            hands.wait(20).await;
        }
        hands.desk(|desk, _, cx| {
            if !is_plugin {
                desk.chat = cx.new(|cx| Chat::new(None, cx));
            }
            desk.chat.update(cx, |chat, cx| {
                for at in 0..59 {
                    chat.push(
                        match at % 3 {
                            0 => Row::Prompt("Change the parser".into()),
                            1 => Row::Reply("The parser now keeps the last line, too. ".repeat(6)),
                            _ => tasks(at),
                        },
                        cx,
                    );
                }
                chat.push(Row::Reply(String::new()), cx);
            });
        });
        let frames = watch(&mut hands);
        hands.wait(700).await;
        frames.borrow_mut().clear();
        let length = if who.is_empty() {
            STREAMED / 6
        } else {
            STREAMED
        };
        let start = Instant::now();
        let mut step = 0;
        while start.elapsed() < length {
            hands.wait(16).await;
            step += 1;
            hands.desk(|desk, _, cx| {
                desk.chat.update(cx, |chat, cx| {
                    chat.change(
                        59,
                        |row| {
                            if let Row::Reply(text) = row {
                                text.push_str(if step % 40 == 0 { "\n\n" } else { "word " });
                                // A chat shows the end, and a very long answer would only measure its own length.
                                if text.len() > 1200 {
                                    text.drain(..600);
                                }
                            }
                        },
                        cx,
                    );
                    if step % 6 == 0 {
                        chat.change(56, |row| *row = tasks(step / 6), cx);
                    }
                });
            });
        }
        let frames = frames.borrow();
        if who.is_empty() {
            drop(frames);
            close(hands);
            continue;
        }
        let between = frames.windows(2).map(|pair| pair[1].begun - pair[0].begun);
        println!("  {who}: {} frames", frames.len());
        println!(
            "    layout and drawing          {}",
            middle_and_95(frames.iter().map(|frame| frame.done - frame.begun))
        );
        println!("    from one frame to the next  {}", middle_and_95(between));
        drop(frames);
        close(hands);
    }
}

fn tasks(step: usize) -> Row {
    let names = [
        "Read the code",
        "Change the parser",
        "Write a test",
        "Run the tests",
    ];
    let progress = |at: usize| match (step + at) % 3 {
        0 => Progress::Completed,
        1 => Progress::InProgress,
        _ => Progress::Pending,
    };
    Row::Tasks {
        tasks: names
            .iter()
            .enumerate()
            .map(|(at, name)| ((*name).into(), progress(at)))
            .collect(),
        is_running: true,
    }
}

/// What the system says that this program has in memory.
fn resident() -> u64 {
    let id = std::process::id().to_string();
    let told = Command::new("ps").args(["-o", "rss=", "-p", &id]).output();
    let told = String::from_utf8(told.expect("ps").stdout).expect("text");
    told.trim().parse().expect("a number")
}

async fn memory(bundles: &[String; 4], answers: &Map<String, Value>, cx: &mut AsyncApp) {
    const COPIES: u64 = 8;
    println!(
        "\nMEMORY AND START, {COPIES} of each plugin at once, with their screens but without what GPUI needs for them"
    );
    let state = cx.update(|cx| desk::state(true, "", &Map::new(), None, cx));
    // They stay, so that none gets the memory of the one before.
    let mut all = Vec::new();
    for (bundle, (name, kind, id)) in bundles.iter().zip(PLUGINS) {
        let before = resident();
        let (mut running, mut took, mut used) = (Vec::new(), Vec::new(), 0);
        for _ in 0..COPIES {
            let (engine, mut told) = Engine::start(name.into(), bundle.clone(), state.clone());
            while let Some(tell) = told.next().await {
                if let Tell::Loaded { took: time, .. } = tell {
                    took.push(time);
                    break;
                }
            }
            if !kind.is_empty() {
                engine.ask(Ask::Mount {
                    surface: "main".into(),
                    kind: kind.into(),
                    id: Some(id.to_owned()).filter(|id| !id.is_empty()),
                });
            }
            // It answers what the plugin asks until nothing more comes.
            loop {
                let quiet = cx.background_executor().timer(Duration::from_millis(100));
                match futures::future::select(told.next(), Box::pin(quiet)).await {
                    futures::future::Either::Left((Some(Tell::Call { call, name, input }), _)) => {
                        let question = if name == "rpc" {
                            input["name"].as_str()
                        } else {
                            None
                        };
                        let answer = question.and_then(|name| answers.get(name)).cloned();
                        engine.ask(Ask::Answer {
                            call,
                            result: Ok(answer.unwrap_or_default()),
                        });
                    }
                    futures::future::Either::Left((Some(_), _)) => {}
                    _ => break,
                }
            }
            engine.ask(Ask::Weigh);
            while let Some(tell) = told.next().await {
                if let Tell::Weighs(size) = tell {
                    used = size;
                    break;
                }
            }
            running.push((engine, told));
        }
        let each = resident().saturating_sub(before) / COPIES;
        println!(
            "  {name:26} {:5.1} MB each in the system's eyes, {:4.1} MB of it used by the engine; loaded in {}",
            each as f64 / 1024.,
            used as f64 / f64::from(1 << 20),
            middle_and_95(took),
        );
        all.push(running);
    }
}
