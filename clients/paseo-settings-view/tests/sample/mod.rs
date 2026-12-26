//! What the original showed when it was measured, and a window with the settings.

pub mod local;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{Context, Entity, Task, Window};
use paseo_hosts::{Appearance, Connection, Direct, Endpoint, Machine, ServerId};
use paseo_settings::Device;
use paseo_settings::host::{Change, HostSettings, Metadata, RESUME_PROMPT, Resume, Runtime, Tools};
use paseo_settings::project::{File, ReadProblem, Revision, SaveProblem};
use paseo_settings::providers::{Chosen, Model, Provider, Status};
use paseo_settings::skills::{Saved, Selection, Skills, State};
use paseo_settings::terminals::Profile;
use paseo_settings_view::{
    AppPage, Choices, Host, HostPage, HostStore, Known, Leave, Page, Project, ProjectStore,
    Projects, Reach, SettingsScreen, Speed, Tell, Updates, Way, names,
};
use paseo_shortcuts::Platform;
use paseo_ui::names::Name;
use paseo_ui::shell::Shell;
use paseo_ui::shortcuts::pretend;
use paseo_ui::storage::Memory;
use paseo_ui::window_buttons::WindowButtons;
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub type Place = [f32; 4];

#[derive(Deserialize)]
pub struct Look {
    pub name: String,
    pub size: [f32; 2],
    pub page: Option<String>,
    pub places: Map<String, Value>,
    pub texts: Vec<(String, Place)>,
}

impl Look {
    pub fn page(&self) -> Option<Page> {
        let id = self.page.as_deref()?;
        if let Some(id) = id.strip_prefix("hosts/") {
            let page = HostPage::ALL.iter().find(|page| page.id() == id);
            return page.copied().map(Page::Host);
        }
        let page = AppPage::ALL.iter().find(|page| page.id() == id);
        page.copied().map(Page::App)
    }
}

pub fn looks() -> Vec<Look> {
    serde_json::from_str(include_str!("../original-places.json")).expect("a measurement")
}

/// The daemon with its own settings and the skills.
pub struct Settings {
    pub changes: RefCell<Vec<Change>>,
    /// Why the next change can't be made.
    pub refusal: Cell<Option<&'static str>>,
    pub skills: RefCell<Skills>,
    /// What was agreed to with each selection.
    pub agreed: RefCell<Vec<Vec<String>>>,
    /// The providers that the daemon looked for again.
    pub looked: RefCell<Vec<String>>,
    /// Whether each restart was to close the terminals.
    pub restarts: RefCell<Vec<bool>>,
}

impl Default for Settings {
    fn default() -> Self {
        let skills = Skills {
            state: State::NotInstalled,
            work: vec![],
            available: [
                "paseo",
                "paseo-advisor",
                "paseo-committee",
                "paseo-handoff",
                "paseo-help",
                "paseo-plugin",
            ]
            .map(Into::into)
            .into(),
            selection: Selection::All,
        };
        Self {
            changes: RefCell::default(),
            refusal: Cell::default(),
            skills: skills.into(),
            agreed: RefCell::default(),
            looked: RefCell::default(),
            restarts: RefCell::default(),
        }
    }
}

impl Settings {
    fn set(&self, state: State) -> Task<Result<Skills, String>> {
        let mut skills = self.skills.borrow_mut();
        skills.state = state;
        skills.work.clear();
        Task::ready(Ok(skills.clone()))
    }
}

impl HostStore for Settings {
    fn change(&self, change: Change, _: &gpui::App) -> Task<Result<(), String>> {
        if let Some(why) = self.refusal.take() {
            return Task::ready(Err(why.into()));
        }
        self.changes.borrow_mut().push(change);
        Task::ready(Ok(()))
    }

    fn restart(&self, closes_terminals: bool, _: &gpui::App) -> Task<Result<(), String>> {
        self.restarts.borrow_mut().push(closes_terminals);
        self.refusal
            .take()
            .map_or_else(|| Task::ready(Ok(())), |why| Task::ready(Err(why.into())))
    }

    fn update(&self, _: Tell, _: &gpui::App) -> Task<Result<String, String>> {
        self.refusal.take().map_or_else(
            || Task::ready(Ok("0.22.4".into())),
            |why| Task::ready(Err(why.into())),
        )
    }

    fn look_again(&self, provider: &str, _: &gpui::App) -> Task<Result<(), String>> {
        self.looked.borrow_mut().push(provider.into());
        Task::ready(Ok(()))
    }

    fn skills(&self, _: &gpui::App) -> Task<Result<Skills, String>> {
        Task::ready(Ok(self.skills.borrow().clone()))
    }

    fn install_skills(&self, _: &gpui::App) -> Task<Result<Skills, String>> {
        self.set(State::UpToDate)
    }

    fn uninstall_skills(&self, _: &gpui::App) -> Task<Result<Skills, String>> {
        self.set(State::NotInstalled)
    }

    fn select_skills(
        &self,
        selection: Selection,
        agreed: Vec<String>,
        _: &gpui::App,
    ) -> Task<Result<Saved, String>> {
        if let Some(why) = self.refusal.take() {
            return Task::ready(Err(why.into()));
        }
        let mut skills = self.skills.borrow_mut();
        let gone = skills.available.iter().filter(|name| !selection.has(name));
        let gone: Vec<_> = gone.cloned().collect();
        self.agreed.borrow_mut().push(agreed.clone());
        if gone != agreed {
            return Task::ready(Ok(Saved::Deletes(gone)));
        }
        skills.selection = selection;
        Task::ready(Ok(Saved::Done(skills.clone())))
    }
}

/// What a test looks at.
pub struct App {
    pub screen: Entity<SettingsScreen>,
    pub choices: Entity<Choices>,
    pub storage: Rc<Memory>,
    /// Once the settings were done with.
    pub left: Rc<Cell<Option<Leave>>>,
    pub files: Rc<Files>,
    pub settings: Rc<Settings>,
}

/// The daemon with the `paseo.json` of each project.
#[derive(Default)]
pub struct Files {
    pub all: RefCell<BTreeMap<String, Result<File, ReadProblem>>>,
    /// The next one can't be written because of this.
    pub refusal: Cell<Option<SaveProblem>>,
    /// The projects that got a name, or lost it.
    pub renamed: RefCell<Vec<(String, Option<String>)>>,
    /// Those that got an icon, or lost it.
    pub icons: RefCell<Vec<(String, Option<Vec<u8>>)>>,
}

/// The icon of the only website that there is.
pub const ICON: &[u8] = b"an icon";

impl Files {
    pub fn config(&self, name: &str) -> Value {
        let all = self.all.borrow();
        all[&format!("/{name}")]
            .as_ref()
            .expect("a file")
            .config
            .clone()
    }

    /// Somebody else writes it.
    pub fn write(&self, name: &str, config: Value) -> File {
        let mut all = self.all.borrow_mut();
        let own = all.entry(format!("/{name}"));
        let own = own.or_insert(Err(ReadProblem::Invalid));
        let before = own.as_ref().ok().and_then(|file| file.revision);
        let file = File {
            config,
            revision: Some(Revision {
                modified_ms: before.map_or(1., |before| before.modified_ms + 1.),
                size: 1.,
            }),
            has_uncommitted_setup: name == "shop",
        };
        *own = Ok(file.clone());
        file
    }
}

impl ProjectStore for Files {
    fn read(&self, root: &str, _: &gpui::App) -> Task<Result<File, ReadProblem>> {
        Task::ready(self.all.borrow()[root].clone())
    }

    fn write(
        &self,
        root: &str,
        config: Value,
        known: Option<Revision>,
        _: &gpui::App,
    ) -> Task<Result<File, SaveProblem>> {
        let revision = match &self.all.borrow()[root] {
            Ok(file) => file.revision,
            Err(_) => None,
        };
        Task::ready(if let Some(refusal) = self.refusal.take() {
            Err(refusal)
        } else if revision == known {
            Ok(Self::write(self, &root[1..], config))
        } else {
            Err(SaveProblem::Stale)
        })
    }

    fn rename(&self, id: &str, name: Option<&str>, _: &gpui::App) -> Task<Result<(), String>> {
        if name == Some("taken") {
            return Task::ready(Err("There is one already".into()));
        }
        let renamed = (id.to_owned(), name.map(str::to_owned));
        self.renamed.borrow_mut().push(renamed);
        Task::ready(Ok(()))
    }

    fn set_icon(
        &self,
        id: &str,
        picture: Option<&[u8]>,
        _: &gpui::App,
    ) -> Task<Result<(), String>> {
        let set = (id.to_owned(), picture.map(<[u8]>::to_vec));
        self.icons.borrow_mut().push(set);
        Task::ready(Ok(()))
    }

    fn load_icon(&self, address: &str, _: &gpui::App) -> Task<Result<Arc<[u8]>, String>> {
        Task::ready(match address {
            "https://example.com" => Ok(ICON.into()),
            _ => Err("Download failed (404)".into()),
        })
    }
}

/// What the original was measured with.
pub fn files() -> Rc<Files> {
    let files = Files::default();
    files.write(
        "shop",
        json!({
            "worktree": { "setup": ["npm ci", "npm run build"], "teardown": "docker compose down" },
            "scripts": {
                "dev": { "type": "service", "command": "npm run dev", "port": 3000 },
                "test": { "command": "npm test" },
            },
            "metadataGeneration": { "branchName": { "instructions": "Start with feat/ or fix/" } },
        }),
    );
    let blank = File {
        config: json!({}),
        revision: None,
        has_uncommitted_setup: false,
    };
    let mut all = files.all.borrow_mut();
    all.insert("/blank".into(), Ok(blank));
    all.insert("/broken".into(), Err(ReadProblem::Invalid));
    drop(all);
    Rc::new(files)
}

pub fn projects() -> Projects {
    let project = |name: &str| Project {
        id: name.to_owned().into(),
        key: project_key(name).into(),
        name: name.to_owned().into(),
        own_name: None,
        root: format!("/{name}").into(),
        has_own_icon: name == "shop",
    };
    Projects {
        host: "host".into(),
        takes_icons: true,
        all: ["blank", "broken", "shop"].map(project).into(),
        ..Projects::default()
    }
}

/// Those that Paseo has at first.
pub fn profiles() -> Vec<Profile> {
    let own = [
        ("claude", "Claude Code", "{{{prompt}}}"),
        ("codex", "Codex", "{{{prompt}}}"),
        ("opencode", "OpenCode", "--prompt={{{prompt}}}"),
        ("pi", "Pi", "{{{prompt}}}"),
    ];
    let own = own.map(|(id, name, arg)| Profile {
        id: id.into(),
        name: name.into(),
        command: id.into(),
        args: vec![arg.into()],
        icon: Some(id.into()),
    });
    own.into()
}

/// Those that the original had when it was measured. All real ones were turned off.
fn providers(own_large: Model) -> Vec<Provider> {
    let provider = |(id, label): (&str, &str), status, models| Provider {
        id: id.into(),
        label: label.into(),
        is_on: true,
        status,
        models,
        answered: Some(jiff::Timestamp::now().to_string()),
        docs: None,
    };
    let missing = |own| provider(own, Status::Unavailable, vec![]);
    let real = [
        ("claude", "Claude"),
        ("codex", "Codex"),
        ("copilot", "Copilot"),
        ("opencode", "OpenCode"),
        ("pi", "Pi"),
        ("omp", "Oh My Pi"),
    ];
    let mut all: Vec<_> = real.map(missing).into();
    let six = (0..6).map(|at| Model {
        id: at.to_string(),
        ..own_large.clone()
    });
    let mock = ("mock", "Mock Load Test");
    all.push(provider(mock, Status::Ready, six.collect()));
    let more = [
        ("mock-slow", "Mock Slow Provider"),
        ("antigravity", "Antigravity"),
        ("mistral-vibe", "Mistral Vibe"),
        ("muse", "Muse Code"),
    ];
    all.extend(more.map(missing));
    all.push(provider(("echo", "Echo"), Status::Ready, vec![own_large]));
    let why = "ACP agent process exited before initialization completed (exit code 1)";
    let failed = Status::Failed(Some(why.into()));
    all.push(Provider {
        answered: None,
        ..provider(("broken", "Broken"), failed, vec![])
    });
    all
}

pub fn project_key(name: &str) -> String {
    format!("host:srv_parity:/{name}")
}

/// The one that the original was measured with.
const SHORTCUT: &str = "paseo/settings.toggle";

/// The keys that are pressed after that.
pub fn keys(look: &str) -> &'static [&'static str] {
    match look.trim_end_matches("-phone") {
        "shortcut-recording" => &["ctrl-k", "cmd-b"],
        _ => &[],
    }
}

/// What opens the thing in the picture, one press after the other.
pub fn way(look: &str) -> Vec<Name> {
    let project = |name| names::project(&project_key(name));
    match look.trim_end_matches("-phone") {
        "project" => vec![project("shop")],
        "blank-project" => vec![project("blank")],
        "broken-project" => vec![project("broken")],
        "script" => vec![project("shop"), names::text("dev")],
        "tool-groups" => vec![names::TOOLS_ROW],
        "prompt" => vec![names::EDIT_PROMPT],
        "instructions" => vec![names::INSTRUCTIONS_ROW],
        "skills" => vec![names::CHOOSE_SKILLS],
        "resume" => vec![names::EDIT_RESUME],
        "shortcut-menu" => vec![names::shortcut_actions(SHORTCUT)],
        "shortcut-recording" => vec![
            names::shortcut_actions(SHORTCUT),
            names::bind_shortcut(SHORTCUT),
        ],
        "provider" => vec![names::provider("echo")],
        "broken-provider" => vec![names::provider("broken")],
        "add-model" => vec![names::provider("echo"), names::ADD_MODEL],
        "profile" => vec![names::edit_profile("claude")],
        _ => vec![],
    }
}

/// A window as in a browser, where the original was measured, with the settings in it.
pub fn shell(window: &mut Window, cx: &mut Context<Shell>) -> (Shell, App) {
    let storage = Rc::new(Memory::default());
    let left = Rc::new(Cell::new(None));
    let files = files();
    let settings = Rc::new(Settings::default());
    // Also where the tests run on something else.
    let browser = Platform {
        is_mac: true,
        is_desktop: false,
    };
    pretend(browser, cx);
    let mut shell = Shell::new(window, cx);
    shell.set_window_buttons(WindowButtons::Outside, cx);
    let own = cx.entity();
    let choices = cx.new(|_| Choices::load(Device::Desk, storage.clone()));
    let screen = cx.new(|cx| {
        let mut screen = SettingsScreen::new(&own, choices.clone(), window, cx);
        screen.set_host(Some(host(true)), cx);
        screen.set_known(known(), cx);
        screen.set_host_store(Some(settings.clone()), cx);
        let tools = Tools::new(true, true, |_| None);
        let runtime = Runtime {
            resume: Some(Resume {
                is_on: true,
                prompt: RESUME_PROMPT.into(),
            }),
            releases_idle: Some(true),
        };
        let own_large = Model {
            id: "own/large".into(),
            label: "Own large".into(),
            description: None,
        };
        let echo = Chosen {
            added: vec![own_large.clone()],
            shown: vec![],
        };
        let own = HostSettings {
            providers: paseo_settings::providers::Choices {
                of: [("echo".into(), echo)].into(),
                has_shown: true,
            },
            runtime,
            tools,
            terminal_profiles: Some(profiles()),
            metadata: Some(Metadata {
                model: None,
                instructions: Some(String::new()),
            }),
            ..HostSettings::default()
        };
        screen.set_host_settings(own, cx);
        screen.set_providers(Ok(providers(own_large)), cx);
        screen.set_project_store(Some(files.clone()), cx);
        screen.set_projects(projects(), cx);
        screen
    });
    let own = left.clone();
    cx.subscribe(&screen, move |_, _, leave: &Leave, _| own.set(Some(*leave)))
        .detach();
    shell.start(cx);
    shell.show_in_front(screen.clone().into(), window, cx);
    let app = App {
        screen,
        choices,
        storage,
        left,
        files,
        settings,
    };
    (shell, app)
}

pub fn host(has_mcp_server: bool) -> Host {
    Host {
        id: ServerId::new("parity").expect("an id"),
        label: "Parity".into(),
        machine: Machine::Server,
        reach: Reach::Online,
        has_mcp_server,
        has_skills: true,
        keeps_profiles: true,
        keeps_terminals: true,
        updates: Updates::No,
    }
}

/// One that is reached, with a second way that is not used, and one that is not.
pub fn known() -> Vec<Known> {
    let way = |place: &str, speed, is_active| Way {
        connection: Connection::Tcp(Direct {
            endpoint: Endpoint::read(place).expect("an address"),
            use_tls: false,
        }),
        speed,
        is_active,
    };
    let known = |id: &str, label: &str, reach, ways| Known {
        id: ServerId::new(id).expect("an id"),
        label: label.to_owned().into(),
        appearance: Appearance::default(),
        detected: None,
        reach,
        version: Some("0.22.4".into()),
        problem: None,
        ways,
    };
    let near = way("127.0.0.1:7000", Speed::Microseconds(2_000), true);
    let far = way("box.example.com:7000", Speed::TimedOut, false);
    let other = way("other.example.com:7000", Speed::TimedOut, false);
    vec![
        known("parity", "Parity", Reach::Online, vec![near, far]),
        known("other", "Other", Reach::Offline, vec![other]),
    ]
}

/// The one that the original had when it was measured.
pub fn measured() -> Known {
    let mut host = known().remove(0);
    host.id = ServerId::new("srv_parity").expect("an id");
    host.ways.truncate(1);
    // Short, because text is wider here than it is there.
    host.ways[0].connection = Connection::Tcp(Direct {
        endpoint: Endpoint::read("box:7000").expect("an address"),
        use_tls: false,
    });
    host.ways[0].speed = Speed::Unknown;
    host
}
