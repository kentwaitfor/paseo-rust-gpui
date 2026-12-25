//! What the original showed when it was measured, and a window with the settings.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, Window};
use paseo_hosts::{Appearance, Direct, Endpoint, Machine, ServerId};
use paseo_settings::Device;
use paseo_settings_view::{
    AppPage, Choices, Host, Known, Leave, Page, Reach, SettingsScreen, Speed, Way,
};
use paseo_ui::shell::Shell;
use paseo_ui::storage::Memory;
use paseo_ui::window_buttons::WindowButtons;
use serde::Deserialize;
use serde_json::{Map, Value};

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
        let page = AppPage::ALL.iter().find(|page| page.id() == id);
        page.copied().map(Page::App)
    }
}

pub fn looks() -> Vec<Look> {
    serde_json::from_str(include_str!("../original-places.json")).expect("a measurement")
}

/// What a test looks at.
pub struct App {
    pub screen: Entity<SettingsScreen>,
    pub choices: Entity<Choices>,
    pub storage: Rc<Memory>,
    pub has_left: Rc<Cell<bool>>,
}

/// A window as in a browser, where the original was measured, with the settings in it.
pub fn shell(window: &mut Window, cx: &mut Context<Shell>) -> (Shell, App) {
    let storage = Rc::new(Memory::default());
    let has_left = Rc::new(Cell::new(false));
    let mut shell = Shell::new(window, cx);
    shell.set_window_buttons(WindowButtons::Outside, cx);
    let own = cx.entity();
    let choices = cx.new(|_| Choices::load(Device::Desk, storage.clone()));
    let screen = cx.new(|cx| {
        let mut screen = SettingsScreen::new(&own, choices.clone(), window, cx);
        screen.set_host(Some(host(true)), cx);
        screen.set_known(known(), cx);
        screen
    });
    let left = has_left.clone();
    cx.subscribe(&screen, move |_, _, _: &Leave, _| left.set(true))
        .detach();
    shell.start(cx);
    shell.show_in_front(screen.clone().into(), window, cx);
    let app = App {
        screen,
        choices,
        storage,
        has_left,
    };
    (shell, app)
}

pub fn host(has_mcp_server: bool) -> Host {
    Host {
        label: "Parity".into(),
        machine: Machine::Server,
        reach: Reach::Online,
        has_mcp_server,
    }
}

/// One that is reached, with a second way that is not used, and one that is not.
pub fn known() -> Vec<Known> {
    let way = |place: &str, speed, is_active| Way {
        connection: Direct {
            endpoint: Endpoint::read(place).expect("an address"),
            use_tls: false,
        },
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
    host.ways[0].connection.endpoint = Endpoint::read("box:7000").expect("an address");
    host.ways[0].speed = Speed::Unknown;
    host
}
