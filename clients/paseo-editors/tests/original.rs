//! Looks for editors on made-up devices, which has to find and start them as Paseo's app does.
//!
//! `clients/compare/record-editors.mjs` made the stories. `PASEO_STORIES` names a file with others.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::num::NonZeroU32;

use paseo_editors::{
    Disk, Entry, EntryKind, Icon, Kind, Launch, Machine, Offer, Preference, Refusal, Request,
    System, chosen, editor, file_manager, launch, offered, open_by_default,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Story {
    platform: String,
    env: BTreeMap<String, String>,
    paths: Vec<String>,
    entries: Vec<Listed>,
    /// Why the workspace can't be listed.
    listed: Option<String>,
    offered: Vec<Offered>,
    opened: Vec<Opened>,
    by_default: ByDefault,
    choice: Choice,
}

#[derive(Deserialize)]
struct Listed {
    name: String,
    kind: String,
}

#[derive(Deserialize)]
struct Offered {
    workspace: Option<String>,
    is: Value,
}

#[derive(Deserialize)]
struct Opened {
    ask: Ask,
    is: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Ask {
    editor_id: String,
    workspace_path: String,
    file_path: Option<String>,
    line: Option<NonZeroU32>,
    column: Option<NonZeroU32>,
}

#[derive(Deserialize)]
struct ByDefault {
    path: String,
    is: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    host: String,
    project: String,
    kept: BTreeMap<String, String>,
    wants: Option<String>,
    key: String,
    offered: Vec<String>,
    chosen: Option<String>,
}

impl Disk for Story {
    fn exists(&self, path: &str) -> bool {
        self.paths.iter().any(|known| known == path)
    }

    fn list(&self, _: &str) -> io::Result<Vec<Entry>> {
        if let Some(code) = &self.listed {
            let kind = match &**code {
                "EACCES" => ErrorKind::PermissionDenied,
                "ENOTDIR" => ErrorKind::NotADirectory,
                _ => ErrorKind::Other,
            };
            return Err(io::Error::new(kind, "It can't be read"));
        }
        let entries = self.entries.iter().map(|entry| Entry {
            name: entry.name.clone(),
            kind: match &*entry.kind {
                "file" => EntryKind::File,
                "directory" => EntryKind::Folder,
                _ => EntryKind::Other,
            },
        });
        Ok(entries.collect())
    }
}

fn written(launch: Result<Launch, Refusal>) -> Value {
    match launch {
        Ok(Launch::Start {
            command,
            arguments,
            environment,
        }) => json!({ "start": command, "args": arguments, "env": environment }),
        Ok(Launch::Open(path)) => json!({ "open": path }),
        Ok(Launch::Reveal(path)) => json!({ "reveal": path }),
        Err(refusal) => json!({ "error": refusal.to_string() }),
    }
}

fn compare(story: &Story) {
    let machine = Machine {
        system: match &*story.platform {
            "darwin" => System::MacOs,
            _ => System::Linux,
        },
        environment: &story.env,
        home: "/home/me",
        disk: story,
    };
    for Offered { workspace, is } in &story.offered {
        let own = match offered(&machine, workspace.as_deref()) {
            Err(error) => json!({ "error": error.to_string() }),
            Ok(offers) => offers
                .iter()
                .map(|offer| {
                    let kind = match offer.kind {
                        Kind::Editor => "editor",
                        Kind::FileManager => "file-manager",
                    };
                    let icon = match offer.icon {
                        Icon::Picture(name) => json!({ "kind": "image", "name": name }),
                        Icon::Folder => json!({ "kind": "symbol", "name": "folder" }),
                        Icon::Terminal => json!({ "kind": "symbol", "name": "terminal" }),
                    };
                    json!({ "id": offer.id, "label": offer.label, "kind": kind, "icon": icon })
                })
                .collect(),
        };
        assert_eq!(own, *is, "{workspace:?}");
    }
    for Opened { ask, is } in &story.opened {
        let request = Request {
            workspace: ask.workspace_path.clone(),
            file: ask.file_path.clone(),
            line: ask.line,
            column: ask.column,
        };
        let own = written(launch(&ask.editor_id, &request, &machine));
        assert_eq!(own, *is, "{}: {request:?}", ask.editor_id);
    }
    let ByDefault { path, is } = &story.by_default;
    assert_eq!(written(open_by_default(path, &machine)), *is);

    let choice = &story.choice;
    let preference = Preference::new(&choice.host, &choice.project);
    assert_eq!(preference.key(), choice.key);
    let wants = preference.read(|key| choice.kept.get(key).cloned());
    assert_eq!(wants, choice.wants);
    let all: Vec<_> = choice.offered.iter().map(String::as_str).collect();
    assert_eq!(chosen(&all, wants.as_deref()), choice.chosen.as_deref());
}

#[test]
fn it_finds_and_starts_what_the_original_does() {
    let other = std::env::var("PASEO_STORIES").ok();
    let other = other.map(|file| std::fs::read_to_string(file).unwrap());
    let stories = other
        .as_deref()
        .unwrap_or(include_str!("original-stories.jsonl"));
    for (number, story) in stories.lines().enumerate() {
        println!("story {number}");
        compare(&serde_json::from_str(story).unwrap());
    }
}

#[test]
fn menus_name_the_editor_that_the_person_wants() {
    let offer = |id, kind| Offer {
        id,
        label: id,
        kind,
        icon: Icon::Terminal,
    };
    let all = [
        offer("finder", Kind::FileManager),
        offer("cursor", Kind::Editor),
        offer("zed", Kind::Editor),
    ];
    let named = |wants| editor(&all, wants).map(|offer| offer.id);
    assert_eq!(named(Some("zed")), Some("zed"));
    for other in [None, Some("gone"), Some("finder")] {
        assert_eq!(named(other), Some("cursor"));
    }
    assert_eq!(editor(&all[..1], None), None);
    assert_eq!(file_manager(&all).map(|offer| offer.id), Some("finder"));
    assert_eq!(file_manager(&all[1..]), None);
}
