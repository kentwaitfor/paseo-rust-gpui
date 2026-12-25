//! What the original app did with the same keys, as `compare/record-shortcuts.mjs` wrote it down.
//! `PASEO_SHORTCUTS=<file> cargo test -p paseo-shortcuts` reads another recording.

use std::collections::HashSet;
use std::time::Duration;
use std::{env, fs};

use paseo_shortcuts::{
    Action, Actions, Changes, Conflict, Digit, Focus, Id, Keys, Meeting, Modifier, Outcome,
    Platform, Press, Shortcuts, Situation,
};
use serde_json::{Value, json};

#[derive(Default)]
struct App {
    absent: HashSet<String>,
    declined: HashSet<String>,
    ran: Value,
}

impl Actions for App {
    fn can_run(&self, action: Action) -> bool {
        !self.absent.contains(action.id())
    }

    fn run(&mut self, action: Action, digit: Option<Digit>) -> bool {
        let id = action.id();
        if self.absent.contains(id) || self.declined.contains(id) {
            return false;
        }
        self.ran = json!([id, digit.map(Digit::get)]);
        true
    }
}

fn texts(list: &Value) -> impl Iterator<Item = &str> {
    let list = list.as_array().expect("a list");
    list.iter().map(|text| text.as_str().expect("a text"))
}

fn press(short: &Value) -> Press {
    let [key, place, held] = [0, 1, 2].map(|at| short[at].as_str().expect("a text"));
    Press {
        key: key.to_owned(),
        place: place.to_owned(),
        ctrl: held.contains('c'),
        alt: held.contains('a'),
        shift: held.contains('s'),
        meta: held.contains('m'),
        repeats: held.contains('r'),
    }
}

fn focus(name: &Value) -> Focus {
    match name.as_str().expect("a name") {
        "terminal" => Focus::Terminal,
        "message-input" => Focus::MessageInput,
        "command-center" => Focus::CommandCenter,
        "editable" => Focus::Editable,
        "browser" => Focus::Browser,
        "other" => Focus::Other,
        name => panic!("no focus is called {name}"),
    }
}

fn told(modifier: Option<Modifier>) -> Value {
    json!(modifier.map(|modifier| match modifier {
        Modifier::Alt => "Alt",
        Modifier::Meta => "Meta",
        Modifier::Control => "Control",
    }))
}

fn told_conflict(conflict: &Conflict) -> [&'static str; 3] {
    let kind = match conflict.kind {
        Meeting::Same => "exact",
        Meeting::Begins => "prefix",
    };
    [conflict.one.as_str(), conflict.other.as_str(), kind]
}

fn id_of(shortcuts: &Shortcuts, id: &Value) -> Id {
    let mut all = shortcuts.all().iter().map(|shortcut| shortcut.id);
    all.find(|known| known.as_str() == id).expect("a known id")
}

fn plays(shortcuts: &mut Shortcuts, story: &Value, platform: Platform) {
    let mut app = App::default();
    let mut time = Duration::ZERO;
    for (at, step) in story["steps"].as_array().expect("steps").iter().enumerate() {
        if let Some(wait) = step["wait"].as_u64() {
            time += Duration::from_millis(wait);
        } else if step["forgets"] == true {
            shortcuts.start_over();
        } else if step["changes"].is_object() {
            shortcuts.change(Changes::read(&step["changes"].to_string()));
        } else if step["absent"].is_array() {
            app.absent = texts(&step["absent"]).map(str::to_owned).collect();
            app.declined = texts(&step["declined"]).map(str::to_owned).collect();
        } else {
            let now = Situation {
                platform,
                focus: focus(&step["focus"]),
                has_command_center: step["center"] == true,
            };
            app.ran = Value::Null;
            let outcome = shortcuts.press(&press(&step["press"]), &now, time, &mut app);
            let said = match outcome {
                Outcome::Passed => json!(false),
                Outcome::Waiting => json!(true),
                Outcome::Ran(id) => json!(id.as_str()),
            };
            assert_eq!(
                (&said, &app.ran),
                (&step["said"], &step["ran"]),
                "{at}: {step}"
            );
        }
    }
}

fn shows(shortcuts: &Shortcuts, story: &Value, platform: Platform) {
    let shown = |keys: Option<&Keys>| json!(keys.map(|keys| keys.shown(platform.is_mac)));
    for searched in story["searched"].as_array().expect("searches") {
        let sections = shortcuts.sections(platform, searched[0].as_str().expect("words"));
        let sections = sections.iter().map(|section| {
            let rows = section.rows.iter().map(|row| {
                let shortcut = row.shortcut;
                let keys = shown(shortcut.keys.as_ref());
                json!([row.id(), row.label, row.note, shortcut.id.as_str(), keys])
            });
            json!([section.id, section.title, rows.collect::<Vec<_>>()])
        });
        let sections = sections.collect::<Vec<_>>();
        assert_eq!(json!(sections), searched[1], "{}", searched[0]);
    }

    let mut seen = HashSet::new();
    let actions = shortcuts.all().iter().map(|shortcut| shortcut.action);
    let actions = actions.filter(|action| seen.insert(*action));
    let keys = actions.map(|action| shown(shortcuts.keys_of(action, platform)));
    assert_eq!(json!(keys.collect::<Vec<_>>()), story["keys"]);
    let [forth, back] = [Action::SwitchWorkspace, Action::SwitchWorkspaceBack];
    let held = |action| told(shortcuts.held_until(action, platform));
    assert_eq!(json!([held(forth), held(back)]), story["release"]);
    assert_eq!(json!(shortcuts.only_key(forth, platform)), story["cycle"]);
    assert_eq!(told(shortcuts.held_for_numbers(platform)), story["numbers"]);
}

fn changes(shortcuts: &Shortcuts, story: &Value, platform: Platform) {
    let conflicts = shortcuts.conflicts(platform);
    let conflicts = conflicts.iter().map(told_conflict).collect::<Vec<_>>();
    assert_eq!(json!(conflicts), story["conflicts"]);
    for capture in story["captures"].as_array().expect("captures") {
        let id = id_of(shortcuts, &capture[0]);
        let keys = Keys::read(capture[1].as_str().expect("keys")).ok();
        let conflicts = keys.and_then(|keys| shortcuts.conflicts_with(id, &keys, platform));
        let conflicts = conflicts.map(|conflicts| {
            let told = conflicts.iter().map(told_conflict);
            told.map(|[_, other, kind]| [other, kind])
                .collect::<Vec<_>>()
        });
        assert_eq!(json!(conflicts), capture[2], "{capture}");
    }
    for written in story["written"].as_array().expect("written") {
        let press = press(&written["press"]);
        let shortcut = shortcuts.get(id_of(shortcuts, &written["id"]));
        let combo = press.written();
        let kept = combo.as_deref();
        let kept = kept.map(|keys| (shortcut.with_any_digit(keys), shortcut.can_end_with(keys)));
        assert_eq!(json!(combo), written["combo"], "{written}");
        assert_eq!(json!(kept), written["kept"], "{written}");
        let held = Some(press.held()).filter(|held| !held.is_empty());
        assert_eq!(json!(held), written["held"], "{written}");
    }
}

#[test]
fn keys_do_what_they_do_in_the_original() {
    let recorded = match env::var("PASEO_SHORTCUTS") {
        Ok(file) => fs::read_to_string(file).expect("the recording"),
        Err(_) => include_str!("original-shortcuts.jsonl").to_owned(),
    };
    for (at, line) in recorded.lines().enumerate() {
        println!("story {at}");
        let story: Value = serde_json::from_str(line).expect("a story");
        let platform = Platform {
            is_mac: story["mac"] == true,
            is_desktop: story["desktop"] == true,
        };
        let mut shortcuts = Shortcuts::new(Changes::read(&story["changes"].to_string()));
        plays(&mut shortcuts, &story, platform);
        shows(&shortcuts, &story, platform);
        changes(&shortcuts, &story, platform);
    }
}
