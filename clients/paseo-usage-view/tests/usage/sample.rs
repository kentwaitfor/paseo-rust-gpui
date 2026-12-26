//! The usage in a window, with hosts whose accounts are made up.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Pixels, Size, Task, Window, div, px, size};
use paseo_protocol::UsageReportEntry;
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, SIDEBAR_USAGE};
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;
use paseo_usage::hosts::Host;
use paseo_usage::list::Wanted;
use paseo_usage::{Preferences, Report, ReportId};
use paseo_usage_view::{
    Hosts, KnownHost, Lines, Setting, Told, Usage, UsageDialog, UsageEvent, UsagePage, UsageRow,
    UsageRowEvent, names,
};
use serde_json::{Value, json};

pub const DESK: Size<Pixels> = size(px(1440.), px(900.));
pub const PHONE: Size<Pixels> = size(px(390.), px(844.));

pub const FIRST: &str = "first";
pub const SECOND: &str = "second";

const START: &str = "2026-01-01T00:00:00.000Z";

pub fn window(id: &str, label: &str, short: &str, used: u32) -> Value {
    json!({ "id": id, "label": label, "shortLabel": short, "summary": true, "usedPct": used })
}

pub fn told(id: &str, label: &str, report: &Value) -> Value {
    let source = id.split(':').next();
    json!({
        "id": id,
        "sourceId": source,
        "sourceLabel": label,
        "account": {},
        "fetchedAt": START,
        "report": report,
    })
}

pub fn available(id: &str, label: &str, windows: &[Value]) -> Value {
    told(
        id,
        label,
        &json!({ "status": "available", "windows": windows }),
    )
}

/// With one window.
pub fn weekly(id: &str, label: &str, used: u32) -> Value {
    available(id, label, &[window("weekly", "Weekly", "wk", used)])
}

pub fn claude() -> Value {
    let windows = [
        window("five_hour", "Session", "5h", 31),
        window("weekly", "Weekly", "wk", 54),
    ];
    available("claude:default", "Claude", &windows)
}

pub fn codex() -> Value {
    let windows = [
        window("session", "Session", "5h", 7),
        window("weekly", "Weekly", "wk", 12),
    ];
    available("codex:default", "Codex", &windows)
}

/// Adds what the source tells besides.
pub fn with(mut told: Value, more: &Value) -> Value {
    let more = more.as_object().unwrap().clone();
    told.as_object_mut().unwrap().extend(more);
    told
}

pub fn read(told: &Value) -> Report {
    serde_json::from_value::<UsageReportEntry>(told.clone())
        .unwrap()
        .into()
}

/// Like the daemons of some hosts.
#[derive(Default)]
pub struct Daemons {
    /// What each host tells.
    pub reports: RefCell<BTreeMap<String, Vec<Value>>>,
    pub asked: RefCell<Vec<(String, Wanted)>>,
    /// Why they answer nothing.
    pub fails: RefCell<Option<String>>,
    /// They are still thinking. What is told before that comes at once.
    pub is_held: Cell<bool>,
    pub told_before: RefCell<Vec<Value>>,
    pub hosts: RefCell<Vec<KnownHost>>,
}

impl Daemons {
    pub fn new(reports: &[Value]) -> Rc<Self> {
        let this = Self::default();
        this.tell(FIRST, reports);
        this.hosts.borrow_mut().push(host(FIRST, "First box"));
        Rc::new(this)
    }

    /// With another host.
    pub fn two(first: &[Value], second: &[Value]) -> Rc<Self> {
        let this = Self::new(first);
        this.tell(SECOND, second);
        this.hosts.borrow_mut().push(host(SECOND, "Second box"));
        this
    }

    pub fn tell(&self, host: &str, reports: &[Value]) {
        self.reports
            .borrow_mut()
            .insert(host.into(), reports.to_vec());
    }

    pub fn fail(&self, why: Option<&str>) {
        self.fails.replace(why.map(Into::into));
    }

    pub fn count(&self) -> usize {
        self.asked.borrow().len()
    }

    pub fn set_setting(&self, setting: Setting) {
        for own in self.hosts.borrow_mut().iter_mut() {
            own.setting = setting;
        }
    }
}

fn host(id: &str, label: &str) -> KnownHost {
    KnownHost {
        host: Host {
            id: id.into(),
            label: label.into(),
            is_connected: true,
            is_connecting: false,
            reports: true,
        },
        machine: Icon::Laptop,
        setting: Setting::default(),
    }
}

/// The hosts as [`Usage`] reaches them.
struct Ways(Rc<Daemons>);

impl Hosts for Ways {
    fn list(
        &self,
        host: &str,
        wanted: Wanted,
        mut told: Told,
        cx: &mut App,
    ) -> Task<Result<Vec<Report>, String>> {
        let daemons = self.0.clone();
        daemons.asked.borrow_mut().push((host.into(), wanted));
        let host = host.to_owned();
        cx.spawn(async move |cx| {
            for own in daemons.told_before.take() {
                cx.update(|cx| told(read(&own), cx));
            }
            while daemons.is_held.get() {
                let timer = cx.background_executor().timer(Duration::from_millis(16));
                timer.await;
            }
            if let Some(why) = daemons.fails.borrow().clone() {
                return Err(why);
            }
            let reports = daemons.reports.borrow();
            Ok(reports[&host].iter().map(read).collect())
        })
    }

    fn turn(&self, _: &str, is_on: bool, _: &mut App) -> Task<Result<(), String>> {
        if let Some(why) = self.0.fails.borrow().clone() {
            return Task::ready(Err(why));
        }
        self.0.set_setting(Setting {
            is_supported: true,
            is_on: Some(is_on),
        });
        Task::ready(Ok(()))
    }
}

/// The settings show the page in the same way.
struct Settings(Entity<UsagePage>);

impl Render for Settings {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p_8().child(self.0.clone())
    }
}

#[derive(Clone)]
struct Made {
    usage: Entity<Usage>,
    row: Entity<UsageRow>,
    shell: Entity<Shell>,
}

pub struct Try {
    pub driver: Driver,
    pub daemons: Rc<Daemons>,
    /// What the row of the sidebar wants to have remembered.
    pub lines: Rc<RefCell<Vec<Lines>>>,
    made: Made,
}

impl Try {
    pub fn open(size: Size<Pixels>, daemons: Rc<Daemons>) -> Self {
        Self::open_with(size, daemons, &Value::Null, Lines::One)
    }

    /// `kept` are the preferences from last time, and `lines` those that the sidebar had.
    pub fn open_with(size: Size<Pixels>, daemons: Rc<Daemons>, kept: &Value, lines: Lines) -> Self {
        let (ways, preferences) = (Rc::new(Ways(daemons.clone())), Preferences::read(kept));
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(vec![]));
        let (out, hears) = (made.clone(), heard.clone());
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
            let usage = cx.new(|_| Usage::new(ways, preferences, true));
            let row = cx.new(|cx| UsageRow::new(usage.clone(), lines, cx));
            shell.draw_usage(row.clone().into(), cx);
            let (own, all) = (cx.entity(), usage.clone());
            cx.subscribe_in(&row, window, move |_, _, event, window, cx| match event {
                UsageRowEvent::Open => {
                    let dialog = cx.new(|cx| UsageDialog::new(all.clone(), cx));
                    let own = own.clone();
                    window.defer(cx, move |window, cx| {
                        own.update(cx, |shell, cx| {
                            shell.open_sheet(names::DIALOG, dialog, window, cx);
                        });
                    });
                }
                UsageRowEvent::Lines(lines) => hears.borrow_mut().push(*lines),
            })
            .detach();
            cx.subscribe(&usage, |shell, usage, event, cx| {
                if let UsageEvent::ShowInSidebar(is_shown) = event {
                    shell.show_usage(*is_shown, cx);
                    usage.update(cx, |usage, cx| usage.set_in_sidebar(*is_shown, cx));
                }
            })
            .detach();
            let shell_entity = cx.entity();
            out.replace(Some(Made {
                usage,
                row,
                shell: shell_entity,
            }));
            shell
        });
        let mut this = Self {
            driver,
            daemons,
            lines: heard,
            made: made.take().expect("it was opened"),
        };
        if size == PHONE {
            let shell = this.made.shell.clone();
            this.driver.update(|window, cx| {
                shell.update(cx, |shell, cx| shell.toggle_sidebar(window, cx));
            });
        }
        this.see_row(true);
        this.settle();
        this
    }

    /// The app tells what it knows of the hosts, and all that moves arrives.
    pub fn settle(&mut self) {
        for _ in 0..2 {
            let (usage, hosts) = (self.made.usage.clone(), self.daemons.hosts.borrow().clone());
            self.driver.update(|_, cx| {
                usage.update(cx, |usage, cx| usage.set_hosts(hosts, cx));
            });
            self.wait_a_little();
        }
    }

    pub fn wait_a_little(&mut self) {
        for _ in 0..40 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    pub fn see_row(&mut self, is_visible: bool) {
        let row = self.made.row.clone();
        self.driver
            .update(|_, cx| row.update(cx, |row, cx| row.set_visible(is_visible, cx)));
    }

    pub fn push(&mut self, told: &Value) {
        let usage = self.made.usage.clone();
        self.driver.update(|_, cx| {
            usage.update(cx, |usage, cx| usage.pushed(FIRST, read(told), cx));
        });
        self.settle();
    }

    pub fn kept(&mut self) -> Value {
        let usage = self.made.usage.clone();
        self.driver
            .update(|_, cx| usage.read(cx).preferences().to_value())
    }

    pub fn show_page(&mut self, host: &str) {
        let Made { usage, shell, .. } = self.made.clone();
        let host = Some(host.to_owned());
        self.driver.update(|window, cx| {
            let page = cx.new(|cx| UsagePage::new(usage, host, cx));
            let settings = cx.new(|_| Settings(page));
            shell.update(cx, |shell, cx| {
                shell.show_in_front(settings.into(), window, cx);
            });
        });
        self.settle();
    }

    pub fn open_dialog(&mut self) {
        self.click(&SIDEBAR_USAGE);
        assert!(self.sees(&names::DIALOG));
    }

    pub fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.settle();
    }

    pub fn press(&mut self, keys: &str) {
        self.driver.press(keys);
        self.settle();
    }

    pub fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    pub fn label(&mut self, name: &Name) -> String {
        let heard = self.driver.heard(name).expect("something to hear");
        heard.label.unwrap_or_default()
    }

    /// What is pinned in the sidebar.
    pub fn summary(&mut self) -> String {
        self.label(&SIDEBAR_USAGE)
    }

    /// The IDs of the cards from top to bottom.
    pub fn cards(&mut self, of: &[&str]) -> Vec<String> {
        let mut seen: Vec<_> = of
            .iter()
            .filter_map(|id| {
                let name = names::report(&ReportId::from(*id));
                let place = self.driver.find(&name)?;
                Some((place.origin.y, (*id).to_owned()))
            })
            .collect();
        seen.sort_by(|one, two| one.0.partial_cmp(&two.0).unwrap());
        seen.into_iter().map(|own| own.1).collect()
    }
}
