//! What is known of the usage on every host.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Context, EventEmitter, Task};
use jiff::Timestamp;
use paseo_ui::icon::Icon;
use paseo_usage::hosts::{Choice, Host};
use paseo_usage::list::{self, FRESH, Wanted};
use paseo_usage::{Preferences, Report};
use web_time::Instant;

/// How long it waits after each failure before it asks again by itself.
const RETRIES: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// Hears a report that is there before the rest of its list.
pub type Told = Box<dyn FnMut(Report, &mut App)>;

type Done<T> = Box<dyn FnOnce(T, &mut App)>;

/// The way to the hosts.
pub trait Hosts {
    fn list(
        &self,
        host: &str,
        wanted: Wanted,
        told: Told,
        cx: &mut App,
    ) -> Task<Result<Vec<Report>, String>>;

    /// Lets the host look for usage, or no longer.
    fn turn(&self, host: &str, is_on: bool, cx: &mut App) -> Task<Result<(), String>>;
}

/// Whether a host looks for usage at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Setting {
    /// An older host always does.
    pub is_supported: bool,
    /// `None` until the host said so.
    pub is_on: Option<bool>,
}

impl Setting {
    pub(crate) fn is_enabled(self) -> bool {
        !self.is_supported || self.is_on == Some(true)
    }

    pub(crate) const fn is_ready(self) -> bool {
        !self.is_supported || self.is_on.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownHost {
    pub host: Host,
    pub machine: Icon,
    pub setting: Setting,
}

impl KnownHost {
    fn tells(&self) -> bool {
        self.host.is_connected && self.host.reports && self.setting.is_enabled()
    }
}

/// The reports of one host.
#[derive(Default)]
struct Reports {
    /// Also those of a list that is still on its way.
    all: Option<Vec<Report>>,
    /// When the last list was complete.
    loaded_at: Option<Instant>,
    failed_at: Option<Instant>,
    /// Why the last list did not come.
    error: Option<String>,
    fetching: Option<Task<()>>,
    /// They want to know how it ends.
    waiting: Vec<Done<bool>>,
}

/// What a part of the interface has to show of a host.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum View {
    Unavailable(String),
    Off(String),
    Loading,
    Error(String),
    Ready {
        reports: Vec<Report>,
        is_fetching: bool,
    },
}

/// What others have to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageEvent {
    PreferencesChanged,
    ShowInSidebar(bool),
}

pub struct Usage {
    ways: Rc<dyn Hosts>,
    hosts: Vec<KnownHost>,
    /// Whether the list of hosts was read.
    knows_hosts: bool,
    active: Option<String>,
    preferences: Preferences,
    is_in_sidebar: bool,
    reports: HashMap<String, Reports>,
}

impl EventEmitter<UsageEvent> for Usage {}

impl Usage {
    pub fn new(ways: Rc<dyn Hosts>, preferences: Preferences, is_in_sidebar: bool) -> Self {
        Self {
            ways,
            hosts: vec![],
            knows_hosts: false,
            active: None,
            preferences,
            is_in_sidebar,
            reports: HashMap::new(),
        }
    }

    pub fn set_hosts(&mut self, hosts: Vec<KnownHost>, cx: &mut Context<Self>) {
        if !self.knows_hosts || self.hosts != hosts {
            self.knows_hosts = true;
            self.hosts = hosts;
            cx.notify();
        }
    }

    /// The host of the workspace that is open, or was last.
    pub fn set_active(&mut self, host: Option<String>, cx: &mut Context<Self>) {
        if self.active != host {
            self.active = host;
            cx.notify();
        }
    }

    pub fn set_in_sidebar(&mut self, is_in_sidebar: bool, cx: &mut Context<Self>) {
        if self.is_in_sidebar != is_in_sidebar {
            self.is_in_sidebar = is_in_sidebar;
            cx.notify();
        }
    }

    pub const fn preferences(&self) -> &Preferences {
        &self.preferences
    }

    /// A host told this by itself.
    pub fn pushed(&mut self, host: &str, report: Report, cx: &mut Context<Self>) {
        if let Some(all) = self.reports.get_mut(host).and_then(|own| own.all.as_mut()) {
            list::pushed(all, report);
            cx.notify();
        }
    }

    pub(crate) const fn is_in_sidebar(&self) -> bool {
        self.is_in_sidebar
    }

    pub(crate) fn change(&mut self, change: impl FnOnce(&mut Preferences), cx: &mut Context<Self>) {
        change(&mut self.preferences);
        cx.emit(UsageEvent::PreferencesChanged);
        cx.notify();
    }

    fn choose<T>(&self, choose: impl FnOnce(Choice<'_>) -> T) -> T {
        let hosts: Vec<_> = self.hosts.iter().map(|own| own.host.clone()).collect();
        choose(Choice {
            picked: self.preferences.host.as_deref(),
            active: self.active.as_deref(),
            hosts: &hosts,
        })
    }

    pub(crate) fn in_sidebar(&self) -> Option<String> {
        self.choose(|choice| choice.in_sidebar().map(|own| own.id.clone()))
    }

    /// Whether a host may still come into the sidebar.
    pub(crate) fn is_pending(&self) -> bool {
        self.in_sidebar().is_none()
            && (!self.knows_hosts || self.choose(|choice| choice.is_pending()))
    }

    pub(crate) fn in_dialog(&self) -> Option<String> {
        self.choose(|choice| choice.in_dialog().map(|own| own.id.clone()))
    }

    pub(crate) fn connected(&self) -> Vec<&KnownHost> {
        let hosts = self.hosts.iter();
        hosts.filter(|own| own.host.is_connected).collect()
    }

    fn host(&self, id: &str) -> Option<&KnownHost> {
        self.hosts.iter().find(|own| own.host.id == id)
    }

    pub(crate) fn label(&self, id: &str) -> String {
        let label = self.host(id).map(|own| own.host.label.clone());
        label.unwrap_or_else(|| id.into())
    }

    pub(crate) fn setting(&self, id: &str) -> Setting {
        self.host(id).map(|own| own.setting).unwrap_or_default()
    }

    /// Whether the host can be asked now.
    pub(crate) fn tells(&self, id: &str) -> bool {
        self.host(id).is_some_and(KnownHost::tells)
    }

    pub(crate) fn all(&self, id: &str) -> &[Report] {
        let own = self
            .reports
            .get(id)
            .filter(|_| self.setting(id).is_enabled());
        own.and_then(|own| own.all.as_deref()).unwrap_or_default()
    }

    /// Whether a list came or failed, or none will come.
    pub(crate) fn is_settled(&self, id: &str) -> bool {
        let setting = self.setting(id);
        if !setting.is_ready() || !setting.is_enabled() {
            return setting.is_ready();
        }
        let own = self.reports.get(id);
        own.is_some_and(|own| own.loaded_at.is_some() || own.failed_at.is_some())
    }

    pub(crate) fn view(&self, id: &str) -> View {
        let host = self.host(id);
        let label = self.label(id);
        if !host.is_some_and(|own| own.host.is_connected) {
            return View::Unavailable(format!("Connect to {label} to see usage"));
        }
        if !host.is_some_and(|own| own.host.reports) {
            return View::Unavailable(format!("Update {label} to see usage"));
        }
        let setting = self.setting(id);
        if setting.is_ready() && !setting.is_enabled() {
            return View::Off(format!("Usage is off on {label}."));
        }
        let own = self.reports.get(id);
        if let Some(all) = own.and_then(|own| own.all.as_ref()) {
            return View::Ready {
                reports: all.clone(),
                is_fetching: own.is_some_and(|own| own.fetching.is_some()),
            };
        }
        match own.and_then(|own| own.error.clone()) {
            Some(error) => View::Error(error),
            None => View::Loading,
        }
    }

    fn is_stale(&self, id: &str, cx: &App) -> bool {
        let loaded_at = self.reports.get(id).and_then(|own| own.loaded_at);
        loaded_at.is_none_or(|at| cx.background_executor().now() - at >= FRESH)
    }

    /// Asks a host that somebody looks at now, unless what it said is new.
    pub(crate) fn look(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.is_stale(id, cx) {
            self.fetch(id, false, cx);
        }
    }

    /// How long until the host is to be asked again.
    pub(crate) fn next_poll(&self, id: &str, cx: &App) -> Duration {
        let now = Timestamp::now();
        let own = self.reports.get(id);
        let updated_at = own.and_then(|own| own.loaded_at.max(own.failed_at));
        let ago = updated_at.map(|at| cx.background_executor().now() - at);
        let updated_at = ago.and_then(|ago| now.checked_sub(ago).ok());
        list::next_poll(self.all(id), updated_at, now)
    }

    /// Asks a host for all, unless it is being asked already. If the user wants it, a failure is
    /// final.
    pub(crate) fn fetch(&mut self, id: &str, is_forced: bool, cx: &mut Context<Self>) {
        let is_fetching = self
            .reports
            .get(id)
            .is_some_and(|own| own.fetching.is_some());
        if is_fetching || !self.tells(id) {
            return;
        }
        let host = id.to_owned();
        let work = cx.spawn(async move |this, cx| {
            let mut retries = RETRIES.iter().filter(|_| !is_forced);
            let result = loop {
                let asked = this.update(cx, |this, cx| {
                    let tried = this.reports.get(&host).and_then(|own| own.all.clone());
                    (
                        tried.unwrap_or_default(),
                        this.ask_all(&host, is_forced, cx),
                    )
                });
                let Ok((tried, answer)) = asked else {
                    return;
                };
                let error = match answer.await {
                    Ok(complete) => break Ok(complete),
                    Err(error) => error,
                };
                let marked = this.update(cx, |this, cx| {
                    if let Some(all) = this.reports_of(&host).all.as_mut() {
                        list::failed(all, &tried);
                    }
                    cx.notify();
                });
                let Some(wait) = retries.next().filter(|_| marked.is_ok()) else {
                    break Err(error);
                };
                cx.background_executor().timer(*wait).await;
            };
            // Without it nobody wants to know any more.
            let _ = this.update(cx, |this, cx| this.finish(&host, result, is_forced, cx));
        });
        self.reports_of(id).fetching = Some(work);
        cx.notify();
    }

    fn reports_of(&mut self, id: &str) -> &mut Reports {
        self.reports.entry(id.into()).or_default()
    }

    fn ask_all(
        &self,
        id: &str,
        is_forced: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<Vec<Report>, String>> {
        let (this, host) = (cx.weak_entity(), id.to_owned());
        let told = move |report: Report, cx: &mut App| {
            let report = seen(report, is_forced);
            // Without it nobody wants to know any more.
            let _ = this.update(cx, |this, cx| {
                list::take(&mut this.reports_of(&host).all, report);
                cx.notify();
            });
        };
        let wanted = Wanted {
            only: None,
            is_forced,
        };
        self.ways.list(id, wanted, Box::new(told), cx)
    }

    fn finish(
        &mut self,
        id: &str,
        result: Result<Vec<Report>, String>,
        is_forced: bool,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let own = self.reports_of(id);
        own.fetching = None;
        let has_worked = result.is_ok();
        match result {
            Ok(complete) => {
                let complete = complete.into_iter().map(|own| seen(own, is_forced));
                own.all = Some(list::settle(own.all.take(), complete.collect()));
                own.loaded_at = Some(now);
                own.error = None;
            }
            Err(error) => {
                own.failed_at = Some(now);
                own.error = Some(error);
            }
        }
        let waiting = std::mem::take(&mut own.waiting);
        cx.notify();
        cx.defer(move |cx| waiting.into_iter().for_each(|done| done(has_worked, cx)));
    }

    /// The user wants all of a host again. If they are on their way, it waits for those.
    pub(crate) fn refresh_all(
        &mut self,
        id: &str,
        done: impl FnOnce(bool, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.fetch(id, true, cx);
        self.reports_of(id).waiting.push(Box::new(done));
    }

    /// The user wants one report again.
    pub(crate) fn refresh(
        &mut self,
        host: &str,
        report: Report,
        done: impl FnOnce(bool, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let wanted = Wanted {
            only: Some(report.id.clone()),
            is_forced: true,
        };
        let answer = self.ways.list(host, wanted, Box::new(|_, _| {}), cx);
        let host = host.to_owned();
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let has_worked = answer.is_ok();
            // Without it nobody wants to know any more.
            let _ = this.update(cx, |this, cx| {
                if let Some(all) = this.reports_of(&host).all.as_mut() {
                    take_one(all, &report, answer);
                }
                cx.notify();
                cx.defer(move |cx| done(has_worked, cx));
            });
        })
        .detach();
    }

    pub(crate) fn turn(
        &self,
        host: &str,
        is_on: bool,
        done: impl FnOnce(Result<(), String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let answer = self.ways.turn(host, is_on, cx);
        cx.spawn(async move |_, cx| {
            let answer = answer.await;
            cx.update(|cx| done(answer, cx));
        })
        .detach();
    }
}

/// The user asked for it, and knows if the source wants to be left alone.
fn seen(report: Report, is_forced: bool) -> Report {
    if is_forced {
        report.acknowledged()
    } else {
        report
    }
}

fn take_one(all: &mut Vec<Report>, tried: &Report, answer: Result<Vec<Report>, String>) {
    match answer {
        Ok(new) => {
            let new = new.into_iter().find(|own| own.id == tried.id);
            list::refreshed(all, &tried.id, new);
        }
        Err(_) => list::failed(all, std::slice::from_ref(tried)),
    }
}
