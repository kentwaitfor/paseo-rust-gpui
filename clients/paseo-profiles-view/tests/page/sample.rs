//! The page in a window, with a daemon that keeps what it is told to.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Pixels, Size, Task, Window, div, px, size};
use paseo_client::providers::Catalog;
use paseo_composer::profiles::roster::Change;
use paseo_composer::{Available, Setup};
use paseo_profiles_view::{ProfileStore, ProfilesPage, Reach};
use paseo_protocol::{AgentProfile, MutableDaemonConfig};
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;
use serde_json::{Value, json};

pub const PHONE: Size<Pixels> = size(px(390.), px(844.));
/// With the drawer over the list.
pub const DESK: Size<Pixels> = size(px(1000.), px(900.));
/// With the drawer beside the list.
pub const WIDE: Size<Pixels> = size(px(1400.), px(900.));
/// Without room for the drawer.
pub const NARROW: Size<Pixels> = size(px(800.), px(900.));

pub fn catalog() -> Catalog {
    let level = |id: &str, label: &str| json!({ "id": id, "label": label });
    let entries = json!([
        {
            "provider": "claude", "status": "ready", "enabled": true, "label": "Claude Code",
            "defaultModeId": "plan",
            "modes": [
                { "id": "plan", "label": "Plan", "description": "Reads and does not write" },
                { "id": "accept-edits", "label": "Accept edits" },
            ],
            "models": [{
                "provider": "claude", "id": "opus", "label": "Opus 5", "isDefault": true,
                "thinkingOptions": [level("low", "Low"), level("high", "High")],
            }],
        },
        {
            "provider": "codex", "status": "ready", "enabled": true, "label": "Codex",
            "models": [{ "provider": "codex", "id": "gpt", "label": "GPT", "isDefault": true }],
        },
    ]);
    serde_json::from_value(entries).unwrap()
}

pub fn profile(id: &str, more: &Value) -> AgentProfile {
    let mut kept = json!({ "id": id, "name": id, "provider": "claude", "model": "opus" });
    let more = more.as_object().unwrap().clone();
    kept.as_object_mut().unwrap().extend(more);
    serde_json::from_value(kept).unwrap()
}

pub fn three() -> Vec<AgentProfile> {
    let notes = "Use for screens and their looks";
    vec![
        profile(
            "One",
            &json!({ "notes": notes, "icon": "palette", "color": "sky" }),
        ),
        profile(
            "Two",
            &json!({ "thinkingOptionId": "high", "modeId": "plan" }),
        ),
        profile("Three", &json!({ "provider": "codex", "model": "gpt" })),
    ]
}

/// Like a daemon.
pub struct Kept {
    pub config: RefCell<MutableDaemonConfig>,
    pub fails: Cell<bool>,
    count: Cell<u32>,
}

impl Kept {
    pub fn new(profiles: Vec<AgentProfile>) -> Rc<Self> {
        let config = json!({ "mcp": { "injectIntoAgents": true }, "providers": {} });
        let mut config: MutableDaemonConfig = serde_json::from_value(config).unwrap();
        config.agent_profiles = Some(profiles);
        Rc::new(Self {
            config: RefCell::new(config),
            fails: Cell::new(false),
            count: Cell::new(0),
        })
    }

    pub fn profiles(&self) -> Vec<AgentProfile> {
        self.config
            .borrow()
            .agent_profiles
            .clone()
            .unwrap_or_default()
    }

    pub fn names(&self) -> Vec<String> {
        let profiles = self.profiles().into_iter();
        profiles.map(|profile| profile.name).collect()
    }
}

impl ProfileStore for Kept {
    fn new_id(&self) -> String {
        self.count.set(self.count.get() + 1);
        format!("new-{}", self.count.get())
    }

    fn change(&self, change: Change, _: &App) -> Task<Result<bool, String>> {
        if self.fails.get() {
            return Task::ready(Err("the disk is full".into()));
        }
        let patch = change.patch(&self.config.borrow());
        let is_changed = patch.is_some();
        if let Some(patch) = patch {
            self.config.borrow_mut().agent_profiles = patch.agent_profiles;
        }
        Task::ready(Ok(is_changed))
    }

    fn options(&self, setup: Setup, _: &App) -> Task<Result<Available, String>> {
        let control = json!({
            "type": "toggle", "key": "fast_mode", "label": "Fast", "description": "Costs more",
        });
        let has = setup.provider == "claude";
        let controls = has.then(|| serde_json::from_value(control).unwrap());
        let value = setup
            .feature_values
            .and_then(|all| all.get("fast_mode").cloned());
        let value = value.unwrap_or(Value::Bool(false));
        let options = has.then(|| ("fast_mode".to_owned(), value));
        Task::ready(Ok(Available {
            controls: controls.into_iter().collect(),
            options: options.into_iter().collect(),
        }))
    }

    fn look_again(&self, _: &str, _: &App) -> Task<Result<(), String>> {
        Task::ready(Ok(()))
    }
}

/// The settings give it the window in the same way.
pub struct Place {
    pub page: Entity<ProfilesPage>,
    pub shell: gpui::WeakEntity<Shell>,
}

impl Render for Place {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = self.shell.upgrade().expect("it is in the shell");
        let room = shell.read(cx).room(window);
        self.page.update(cx, |page, _| page.fit(room));
        div().size_full().child(self.page.clone())
    }
}

/// `store` has what is to see at first.
pub fn page(
    store: Rc<Kept>,
    shell: &Entity<Shell>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ProfilesPage> {
    let page = cx.new(|cx| ProfilesPage::new(shell, window, cx));
    page.update(cx, |page, cx| {
        let profiles = store.profiles();
        page.set_store(Some(store), cx);
        page.set_reach(Reach::Ready, cx);
        page.set_profiles(Some(profiles), cx);
        page.set_providers(Some(catalog()), cx);
    });
    page
}

pub struct Try {
    pub driver: Driver,
    pub page: Entity<ProfilesPage>,
    pub kept: Rc<Kept>,
}

impl Try {
    pub fn open(size: Size<Pixels>, profiles: Vec<AgentProfile>) -> Self {
        let kept = Kept::new(profiles);
        let store = kept.clone();
        let made = Rc::new(RefCell::new(None));
        let out = made.clone();
        let device = Device {
            pointer: if size == PHONE {
                Pointer::Finger
            } else {
                Pointer::Mouse
            },
            ..Device::forgetful()
        };
        let driver = Driver::open_on(device, size, Preference::Auto, move |window, cx| {
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            let own = cx.entity();
            window.defer(cx, move |window, cx| {
                let page = page(store, &own, window, cx);
                out.replace(Some(page.clone()));
                let shell = own.downgrade();
                let place = cx.new(|_| Place { page, shell });
                own.update(cx, |own, cx| own.show_in_front(place.into(), window, cx));
            });
            shell
        });
        let page = made.take().expect("it was opened");
        let mut this = Self { driver, page, kept };
        this.settle();
        this
    }

    /// The daemon tells what it keeps, and all that moves arrives.
    pub fn settle(&mut self) {
        for _ in 0..40 {
            self.driver.wait(Duration::from_millis(16));
        }
        let (page, profiles) = (self.page.clone(), self.kept.profiles());
        self.driver.update(|_, cx| {
            page.update(cx, |page, cx| page.set_profiles(Some(profiles), cx));
        });
        for _ in 0..40 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    pub fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.settle();
    }

    pub fn press(&mut self, keys: &str) {
        self.driver.press(keys);
        self.settle();
    }

    pub fn write(&mut self, name: &Name, text: &str) {
        self.driver.click(name);
        self.driver.press("end");
        self.driver.type_text(text);
        self.settle();
    }

    pub fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    pub fn is_changed(&mut self) -> bool {
        let page = self.page.clone();
        self.driver.update(|_, cx| page.read(cx).is_changed(cx))
    }

    pub fn label(&mut self, name: &Name) -> String {
        let heard = self.driver.heard(name).expect("something to hear");
        heard.label.unwrap_or_default()
    }
}
