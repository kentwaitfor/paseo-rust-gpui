//! Lists what the command center has in random situations, which has to be what the original has.
//!
//! `clients/compare/record-command-center-entries.mjs` made them. `PASEO_ENTRIES` names another recording.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::{env, fs};

use paseo_client::directory::Choice;
use paseo_command_center::{Entry, Look, Shown, SublistName, Task, sort};
use paseo_command_center_view::{Glyph, Looks};
use paseo_composer::controls::{Chosen, Controls, Level, Shape, ToggleOption};
use paseo_composer::models::{Models, Offer, Provider, Row};
use paseo_git_actions::{self as git, Actions, Method, Progress};
use paseo_protocol::{AgentMode, AgentRewindMode, ProviderSnapshotEntry};
use paseo_settings::ThemeChoice;
use paseo_shortcuts::{Changes, Shortcuts};
use paseo_ui::icon::Icon;
use paseo_workspaces::{Choice as OfLabel, Grouping, Label, LabelColor, LabelName};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use paseo_command_center_entries::{
    Do, OpenTab, Panel, Paseo, Place, Root, TabDo, TabKind, Workspace, agent, rewind, root,
    workspace,
};

#[derive(Deserialize)]
struct Story {
    root: ToldRoot,
    workspace: Option<ToldWorkspace>,
    agent: Option<ToldAgent>,
    rewind: Option<Map<String, Value>>,
    /// Their places in the first line of the recording, in order.
    entries: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToldRoot {
    theme: String,
    grouping: String,
    has_keyboard: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
struct ToldWorkspace {
    git: Option<ToldGit>,
    can_archive: bool,
    branch: Option<String>,
    is_pinned: Option<bool>,
    has_setup: bool,
    tabs: usize,
    open: Option<ToldTab>,
    can_split: bool,
    has_browser: bool,
    /// The name, the color and whether the workspace has it.
    labels: Vec<(String, String, bool)>,
}

#[derive(Deserialize)]
struct ToldGit {
    first: Option<String>,
    others: Vec<String>,
}

#[derive(Deserialize)]
struct ToldTab {
    kind: String,
    place: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToldAgent {
    provider: String,
    model: String,
    providers: Vec<ToldProvider>,
    levels: Vec<[String; 2]>,
    level: String,
    modes: Vec<AgentMode>,
    mode: String,
    usual_mode: Option<String>,
    options: Vec<ToldOption>,
}

#[derive(Deserialize)]
struct ToldProvider {
    id: String,
    label: String,
    models: Option<Vec<[String; 2]>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToldOption {
    key: String,
    label: String,
    icon: Option<String>,
    is_on: bool,
}

impl ToldRoot {
    fn root(&self) -> Root {
        let mut themes = ThemeChoice::ALL.iter();
        Root {
            theme: *themes.find(|theme| theme.as_str() == self.theme).unwrap(),
            grouping: match &*self.grouping {
                "project" => Grouping::Project,
                "status" => Grouping::State,
                _ => Grouping::None,
            },
            has_keyboard: self.has_keyboard,
        }
    }
}

fn git_actions() -> impl Iterator<Item = git::Action> {
    use git::Action::{
        Archive, Commit, DisableAutoMerge, EnableAutoMerge, MergeBranch, MergeFromBase,
        MergeRequest, Pull, PullAndPush, Push, Request,
    };
    let others = [
        Commit,
        Pull,
        Push,
        PullAndPush,
        Request,
        DisableAutoMerge,
        MergeBranch,
        MergeFromBase,
        Archive,
    ];
    let ways = Method::ALL.map(|method| [MergeRequest(method), EnableAutoMerge(method)]);
    others.into_iter().chain(ways.into_iter().flatten())
}

impl ToldGit {
    fn actions(&self) -> Actions {
        let offer = |id: &String| git::Offer {
            action: git_actions().find(|action| action.id() == id).unwrap(),
            label: format!("Label of {id}"),
            running: String::new(),
            done: String::new(),
            progress: Progress::Idle,
            is_disabled: false,
            refusal: None,
            starts_group: false,
        };
        Actions {
            first: self.first.as_ref().map(offer),
            others: self.others.iter().map(offer).collect(),
            ..Actions::default()
        }
    }
}

impl ToldAgent {
    /// As the original has it. What is chosen without the user having said so is decided before.
    fn controls(&self) -> Controls {
        let [mut provider, mut agent] = [json!({}), json!({})];
        provider["provider"] = json!(self.provider);
        provider["status"] = json!("ready");
        provider["defaultModeId"] = json!(self.usual_mode);
        // A mode of a known provider has this icon, unless it says another.
        let modes = self.modes.iter().map(|mode| AgentMode {
            icon: mode.icon.clone().or(Some("ShieldCheck".into())),
            ..mode.clone()
        });
        provider["modes"] = json!(modes.collect::<Vec<_>>());
        let provider: ProviderSnapshotEntry = serde_json::from_value(provider).unwrap();
        for (key, value) in [
            ("id", json!("a")),
            ("provider", json!(self.provider)),
            ("cwd", json!("/")),
            ("model", json!(self.model)),
            ("createdAt", json!("2026-01-01T00:00:00.000Z")),
            ("updatedAt", json!("2026-01-01T00:00:00.000Z")),
            ("lastUserMessageAt", json!(null)),
            ("status", json!("idle")),
            ("title", json!(null)),
            ("labels", json!({})),
            ("capabilities", capabilities(&Map::new())),
            ("currentModeId", json!(self.mode)),
            ("availableModes", json!(self.modes)),
            ("persistence", json!(null)),
            ("pendingPermissions", json!([])),
        ] {
            agent[key] = value;
        }
        let agent = serde_json::from_value(agent).unwrap();
        let providers = self.providers.iter().map(|own| {
            let row = |[model, label]: &[String; 2]| Row {
                provider: own.id.clone(),
                provider_label: own.label.clone(),
                model: model.clone(),
                label: label.clone(),
                description: None,
                is_older: false,
            };
            let models = own.models.as_ref();
            let models = models.map(|models| Models::Ready(models.iter().map(row).collect()));
            Provider {
                id: own.id.clone(),
                label: own.label.clone(),
                models: models.unwrap_or(Models::Loading),
                picked: vec![],
            }
        });
        let levels = self.levels.iter().map(|[id, label]| Level {
            id: id.clone(),
            label: paseo_composer::controls::thinking_label(id, Some(label)),
        });
        let options = self.options.iter().map(|own| {
            Shape::Toggle(ToggleOption {
                key: own.key.clone(),
                label: own.label.clone(),
                icon: own.icon.clone(),
                tooltip: String::new(),
                is_on: own.is_on,
            })
        });
        Controls {
            models: Offer {
                providers: providers.collect(),
                provider: self.provider.clone(),
                model: self.model.clone(),
                can_switch: true,
                profiles: None,
                can_edit_profiles: false,
            },
            chosen: Chosen {
                model: Some(self.model.clone()),
                levels: levels.collect(),
                level: Some(self.level.clone()),
            },
            options: options.collect(),
            ..Controls::of(&agent, Some(&[provider]), true)
        }
    }
}

fn of_label((name, color, is_assigned): &(String, String, bool)) -> OfLabel {
    let mut colors = LabelColor::ALL.into_iter();
    OfLabel {
        label: Label {
            name: LabelName::new(name).unwrap(),
            color: colors
                .find(|own| own.label().to_lowercase() == *color)
                .unwrap(),
        },
        is_assigned: *is_assigned,
        is_pending: false,
    }
}

fn capabilities(more: &Map<String, Value>) -> Value {
    let mut all = json!({
        "supportsStreaming": true, "supportsSessionPersistence": true, "supportsDynamicModes": true,
        "supportsMcpServers": true, "supportsReasoningStream": true, "supportsToolInvocations": true,
    });
    all.as_object_mut().unwrap().extend(more.clone());
    all
}

fn entries(story: &Story) -> Vec<Rc<Entry<Paseo>>> {
    let mut entries = root(story.root.root());
    if let Some(told) = &story.workspace {
        let git = told.git.as_ref().map(ToldGit::actions);
        entries.extend(workspace(&Workspace {
            git: git.as_ref(),
            branch: told.branch.as_deref(),
            can_archive: told.can_archive,
            is_pinned: told.is_pinned,
            has_setup: told.has_setup,
            tabs: told.tabs,
            open: told.open.as_ref().map(|open| OpenTab {
                kind: match &*open.kind {
                    "agent" => TabKind::Agent,
                    "terminal" => TabKind::Terminal,
                    "file" => TabKind::File,
                    _ => TabKind::Other,
                },
                place: open.place,
            }),
            can_split: told.can_split,
            has_browser: told.has_browser,
            labels: told.labels.iter().map(of_label).collect(),
        }));
    }
    if let Some(told) = &story.agent {
        entries.extend(agent(&told.controls()));
    }
    if let Some(told) = &story.rewind {
        let told = serde_json::from_value(capabilities(told)).unwrap();
        entries.extend(rewind(&told));
    }
    sort(&mut entries);
    entries
}

/// How the original names what is done.
fn does(does: &Do) -> Value {
    let runs = |id: &str| json!([["runs", format!("paseo/{id}")]]);
    match does {
        Do::Nothing => json!([]),
        Do::Shortcut(action) => json!([["runs", action.id()]]),
        Do::SwitchWorkspace => runs("workspace.switcher.next"),
        Do::ImportSession => json!([["imports"]]),
        Do::ShowHome => json!([["goes", "home"]]),
        Do::ShowSchedules => json!([["goes", "schedules"]]),
        Do::ShowSettings => json!([["goes", "settings"]]),
        Do::Theme(theme) => json!([["theme", theme.as_str()]]),
        Do::GroupBy(Grouping::Project) => json!([["groups", "project"]]),
        Do::GroupBy(Grouping::State) => json!([["groups", "status"]]),
        Do::GroupBy(Grouping::None) => json!([["groups", "none"]]),
        Do::Git(action) => json!([["git", action.id()]]),
        Do::ArchiveWorkspace => json!([["archives"]]),
        Do::RenameWorkspace => runs("workspace.rename"),
        Do::Label(own) => json!([["labels", own.label.name.as_str(), own.is_assigned]]),
        Do::CopyPath => json!([["copies", "path"]]),
        Do::CopyBranch => json!([["copies", "branch"]]),
        Do::ShowSetup => runs("workspace.setup.show"),
        Do::OpenPanel(panel, place) => {
            let panel = match panel {
                Panel::Changes => "changes",
                Panel::Files => "files",
                Panel::ChangeRequest => "pull-request",
            };
            let place = match place {
                Place::Usual => "",
                Place::SidePane => ".side-pane",
                Place::FocusedPane => ".focused-pane",
            };
            runs(&format!("workspace.tab.open.{panel}{place}"))
        }
        Do::Tab(tab) => runs(match tab {
            TabDo::Rename => "workspace.tab.rename-current",
            TabDo::CopyId => "workspace.tab.copy-id",
            TabDo::Reload => "workspace.tab.reload-current",
            TabDo::CopyResumeCommand => "workspace.tab.copy-resume-command",
            TabDo::CopyPath => "workspace.tab.copy-file-path",
            TabDo::RevealInFiles => "workspace.tab.reveal-in-files",
            TabDo::CloseLeft => "workspace.tab.close-left",
            TabDo::CloseRight => "workspace.tab.close-right",
            TabDo::CloseOthers => "workspace.tab.close-others",
        }),
        Do::Model { provider, model } => json!([["model", provider, model]]),
        Do::Agent(Choice::Mode(mode)) => json!([["mode", mode]]),
        Do::Agent(Choice::Thinking(level)) => json!([["thinking", level]]),
        Do::Agent(Choice::Option(key, value)) => json!([["option", key, value]]),
        Do::Agent(Choice::Model(_)) => panic!("a model comes with its provider"),
        Do::Agent(Choice::Several(_)) => panic!("an entry is one choice"),
        Do::Rewind(AgentRewindMode::Conversation) => json!([["rewinds", "conversation"]]),
        Do::Rewind(AgentRewindMode::Files) => json!([["rewinds", "files"]]),
        Do::Rewind(AgentRewindMode::Both) => json!([["rewinds", "both"]]),
    }
}

/// How Lucide calls it, and how thick its lines are.
fn drawn(entry: &Entry<Paseo>) -> Value {
    let (icon, lines) = match entry.icon.expect("an icon") {
        Glyph::Usual(icon) | Glyph::Colored(icon, _) => (icon, json!(2)),
        Glyph::Bold(icon) => (icon, json!(2.2)),
        Glyph::Bolder(icon) => (icon, json!(2.4)),
        Glyph::Swatch(color) => return json!(["swatch", format!("#{color:06x}")]),
        Glyph::Label(color) => return json!(["label", color.label().to_lowercase()]),
    };
    // Theirs were drawn before, by something else that is compared elsewhere.
    if let Task::Run(Do::Git(action)) = &entry.task {
        return json!([action.id(), 2]);
    }
    let name = match icon {
        Icon::Bot | Icon::Provider(_) => {
            let known = ["claude", "codex", "opencode", "own"];
            let mut known = known.into_iter();
            let provider = known.find(|id| Icon::of_provider(id) == icon).unwrap();
            format!("provider {provider}")
        }
        Icon::Columns => "columns-2".into(),
        Icon::Rows => "rows-2".into(),
        Icon::Sliders => "settings-2".into(),
        Icon::Undo => "undo-2".into(),
        icon => {
            let mut name = String::new();
            for letter in format!("{icon:?}").chars() {
                if letter.is_uppercase() && !name.is_empty() {
                    name.push('-');
                }
                name.extend(letter.to_lowercase());
            }
            name
        }
    };
    json!([name, lines])
}

fn plain(entry: &Entry<Paseo>) -> Value {
    let mut told = json!({
        "id": entry.id, "group": entry.group.name, "keywords": entry.keywords, "icon": drawn(entry),
        "visibility": match entry.shown { Shown::Always => "always", Shown::WhenTyped => "query" },
        "does": match &entry.task { Task::Run(task) => does(task), Task::Open(_) => json!([]) },
    });
    match &entry.look {
        Look::Action {
            section,
            title,
            subtitle,
            value,
        } => {
            told["title"] = json!(title);
            for (key, text) in [
                ("sectionTitle", section),
                ("subtitle", subtitle),
                ("value", value),
            ] {
                if let Some(text) = text {
                    told[key] = json!(text);
                }
            }
        }
        Look::Choice { path, chosen } => {
            told["path"] = json!(path);
            told["selected"] = json!(chosen);
        }
    }
    let shortcut = match &entry.task {
        Task::Run(task) => Paseo::shortcut(task),
        Task::Open(list) => {
            (list.name == SublistName::Files).then_some(paseo_shortcuts::Action::SearchFiles)
        }
    };
    if let Some(shortcut) = shortcut {
        told["shortcut"] = json!(shortcut.id());
    }
    if let Task::Open(list) = &entry.task {
        let id = match list.name {
            SublistName::Files => "files",
            SublistName::Models => "models",
            SublistName::Profiles => "profiles",
            SublistName::Themes => "themes",
        };
        let items: Vec<_> = list.entries.iter().map(|entry| plain(entry)).collect();
        told["sublist"] = json!({
            "id": id, "title": list.title, "placeholder": list.placeholder, "items": items,
        });
    }
    told
}

#[test]
fn the_command_center_has_what_the_original_has() {
    let own = include_str!("original-entries.jsonl");
    let recording = env::var("PASEO_ENTRIES").map(|file| fs::read_to_string(file).unwrap());
    let recording = recording.as_deref().unwrap_or(own);
    // The recording names a shortcut for all that could have one.
    let shortcuts = Shortcuts::new(Changes::default());
    let known = shortcuts.all().iter().map(|shortcut| shortcut.action.id());
    let known: BTreeSet<_> = known.collect();
    let has_keys = |entry: &Value| {
        entry["shortcut"]
            .as_str()
            .is_some_and(|id| known.contains(id))
    };

    let mut lines = recording.lines();
    let mut all: Vec<Value> = serde_json::from_str(lines.next().unwrap()).unwrap();
    for entry in &mut all {
        if !has_keys(entry) {
            entry.as_object_mut().unwrap().remove("shortcut");
        }
    }
    for (number, line) in lines.enumerate() {
        let story: Story = serde_json::from_str(line).unwrap();
        let ours: Vec<_> = entries(&story).iter().map(|entry| plain(entry)).collect();
        for (ours, theirs) in ours.iter().zip(&story.entries) {
            assert_eq!(*ours, all[*theirs], "story {number}");
        }
        assert_eq!(ours.len(), story.entries.len(), "story {number}");
    }
}
