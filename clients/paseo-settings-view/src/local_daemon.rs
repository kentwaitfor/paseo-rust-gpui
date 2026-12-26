//! The daemon that the desktop app starts and stops by itself, on the page about the daemon of its
//! host.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Div, Entity, EventEmitter, SharedString, Task,
    WeakEntity, Window, div, px,
};
use paseo_hosts::ServerId;
use paseo_ui::card::{Beside, Room, Texts, card, line, row, rows, section_with};
use paseo_ui::color::Color;
use paseo_ui::control::Press;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::{Name, Named};
use paseo_ui::question::{Question, ask};
use paseo_ui::shell::Shell;
use paseo_ui::switch::switch;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, radius};
use paseo_ui::toast::{self, Toast};

use crate::choices::Choices;
use crate::heading::link_saying;
use crate::local_sheets::{LogSheet, StatusSheet};
use crate::names;

const PAGE: &str = "https://paseo.sh/docs/configuration";
const AMBER: Color = Color::hex(0x00f5_9e0b);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Starting,
    Running,
    Stopped,
}

/// One start of a daemon. A later one can get the same number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: i32,
    pub started_at: String,
}

/// What is known about the daemon in the app's data folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub stage: Stage,
    pub process: Option<Process>,
    pub home: String,
    pub version: Option<String>,
    /// Whether this app started it.
    pub is_own: bool,
    pub log: Log,
}

/// The end of the daemon's log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Log {
    pub path: String,
    pub text: String,
}

/// Why there is no connection to a daemon that was to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoStart {
    NotStarted,
    /// It runs, but its address can't be kept.
    NotKept,
}

/// Reaches the daemon of the desktop app. Few of its errors are shown, so it keeps them in the log.
pub trait LocalDaemon {
    fn look(&self, cx: &App) -> Task<Result<Found, String>>;

    /// Ends once it is in the list of hosts.
    fn start(&self, cx: &App) -> Task<Result<ServerId, NoStart>>;

    /// Leaves one alone that this app did not start.
    fn stop(&self, cx: &App) -> Task<Result<(), String>>;

    /// Stops the one that the person saw, whoever started it.
    fn stop_seen(&self, seen: Process, cx: &App) -> Task<Result<(), String>>;

    /// What the command line tool says about it.
    fn status(&self, cx: &App) -> Task<Result<String, String>>;
}

/// Which host is the daemon of the desktop app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LocalHost {
    /// Nobody knows yet.
    #[default]
    Unknown,
    /// It never ran.
    None,
    Is(ServerId),
}

/// The person turned the daemon on from another page. It is this host.
pub(crate) struct Enabled(pub(crate) ServerId);

pub(crate) struct LocalDaemonCard {
    shell: WeakEntity<Shell>,
    choices: Entity<Choices>,
    daemon: Option<Rc<dyn LocalDaemon>>,
    host: LocalHost,
    found: Option<Found>,
    problem: Option<SharedString>,
    looking: Option<Task<()>>,
    is_managing: bool,
    is_stopping: bool,
    is_asking: bool,
    sizing: Sizing,
}

impl EventEmitter<Enabled> for LocalDaemonCard {}

impl LocalDaemonCard {
    pub(crate) fn new(
        shell: &Entity<Shell>,
        choices: Entity<Choices>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&choices, |_, _, cx| cx.notify()).detach();
        Self {
            shell: shell.downgrade(),
            choices,
            daemon: None,
            host: LocalHost::Unknown,
            found: None,
            problem: None,
            looking: None,
            is_managing: false,
            is_stopping: false,
            is_asking: false,
            sizing: Sizing::Pointer,
        }
    }

    pub(crate) fn set_daemon(
        &mut self,
        daemon: Option<Rc<dyn LocalDaemon>>,
        host: LocalHost,
        cx: &mut Context<Self>,
    ) {
        self.daemon = daemon;
        self.host = host;
        cx.notify();
    }

    pub(crate) const fn fit(&mut self, sizing: Sizing) {
        self.sizing = sizing;
    }

    pub(crate) fn is_host(&self, id: &ServerId) -> bool {
        self.daemon.is_some() && matches!(&self.host, LocalHost::Is(local) if local == id)
    }

    /// Whether this app started the daemon that was seen last.
    pub(crate) fn is_own(&self) -> bool {
        self.found.as_ref().is_some_and(|found| found.is_own)
    }

    /// Whether there is a daemon to turn on, because no host of the list is it.
    pub(crate) fn can_enable(&self, mut hosts: impl Iterator<Item = ServerId>) -> bool {
        self.daemon.is_some()
            && match &self.host {
                LocalHost::Unknown => false,
                LocalHost::None => true,
                LocalHost::Is(local) => hosts.all(|host| host != *local),
            }
    }

    /// Finds out how the daemon is now. What was seen last stays until then.
    pub(crate) fn look(&mut self, cx: &mut Context<Self>) {
        let Some(daemon) = &self.daemon else { return };
        let found = daemon.look(cx);
        self.looking = Some(cx.spawn(async move |card, cx| {
            let found = found.await;
            let _ = card.update(cx, |card, cx| {
                card.looking = None;
                match found {
                    Ok(found) => {
                        card.found = Some(found);
                        card.problem = None;
                    }
                    Err(why) => {
                        card.problem = Some(why.into());
                        say("Unable to load desktop daemon status.", cx);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Turns the daemon on, whatever was chosen before. `and_show` leads to its page.
    pub(crate) fn enable(&mut self, and_show: bool, cx: &mut Context<Self>) {
        let Some(daemon) = self.daemon.clone() else {
            return;
        };
        if self.is_managing {
            return;
        }
        self.is_managing = true;
        self.choices.update(cx, |choices, cx| {
            choices.change_desktop(|own| own.manage_daemon(true), cx);
        });
        let started = daemon.start(cx);
        cx.spawn(async move |card, cx| {
            let started = started.await;
            let _ = card.update(cx, |card, cx| {
                card.is_managing = false;
                match started {
                    Ok(host) => {
                        card.look(cx);
                        if and_show {
                            cx.emit(Enabled(host));
                        }
                    }
                    Err(NoStart::NotStarted) => {
                        say("Unable to update built-in daemon management.", cx);
                    }
                    Err(NoStart::NotKept) => {
                        say(
                            "Built-in daemon started, but Paseo could not save the localhost \
                            connection. Toggle daemon management off and on again, or add \
                            localhost manually.",
                            cx,
                        );
                        card.look(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Leaves the daemon to the person, after a question.
    fn pause(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, yes) = if self.is_own() {
            (
                "This will stop the built-in daemon immediately. Running agents and terminals \
                connected to the built-in daemon will be stopped.",
                "Pause and stop",
            )
        } else {
            (
                "Pause automatic daemon management? The attached daemon will keep running.",
                "Pause management",
            )
        };
        let answer = ask(
            Question::new("Pause built-in daemon", text, yes),
            window,
            cx,
        );
        self.is_managing = true;
        cx.spawn(async move |card, cx| {
            let is_yes = answer.await;
            let stopped = card.update(cx, |card, cx| is_yes.then(|| card.give_up(cx)));
            let stopped = match stopped {
                Ok(Some(stopped)) => stopped.await,
                Ok(None) => Ok(()),
                Err(_) => return,
            };
            let _ = card.update(cx, |card, cx| {
                card.is_managing = false;
                match stopped {
                    Ok(()) if is_yes => card.look(cx),
                    Ok(()) => {}
                    Err(_) => {
                        say(
                            "Built-in daemon management was paused, but Paseo could not stop the \
                            daemon.",
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The choice is kept first, so that it is right even if the daemon does not stop.
    fn give_up(&self, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        self.choices.update(cx, |choices, cx| {
            choices.change_desktop(|own| own.manage_daemon(false), cx);
        });
        let runs = |found: &&Found| found.is_own && found.stage != Stage::Stopped;
        match (&self.daemon, self.found.as_ref().filter(runs)) {
            (Some(daemon), Some(_)) => daemon.stop(cx),
            _ => Task::ready(Ok(())),
        }
    }

    /// Before its host goes from the list. Ends with whether it may.
    pub(crate) fn let_go(&self, cx: &mut Context<Self>) -> Task<bool> {
        let stopped = self.give_up(cx);
        let choices = self.choices.clone();
        cx.spawn(async move |card, cx| {
            let stopped = stopped.await;
            cx.update(|cx| {
                if stopped.is_err() {
                    choices.update(cx, |choices, cx| {
                        choices.change_desktop(|own| own.manage_daemon(true), cx);
                    });
                }
                let _ = card.update(cx, |card, cx| card.look(cx));
            });
            stopped.is_ok()
        })
    }

    /// Stops it, after a question that names it.
    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(daemon) = self.daemon.clone() else {
            return;
        };
        self.is_stopping = true;
        let now = daemon.look(cx);
        cx.spawn_in(window, async move |card, cx| {
            let stopped = async {
                let found = now.await?;
                let Some(process) = found.process.clone() else {
                    return Ok(());
                };
                let question = stop_question(&found, &process);
                let answer = cx.update(|window, cx| ask(question, window, cx));
                let Ok(answer) = answer else { return Ok(()) };
                if !answer.await {
                    return Ok(());
                }
                match cx.update(|_, cx| daemon.stop_seen(process, cx)) {
                    Ok(stopped) => stopped.await,
                    Err(_) => Ok(()),
                }
            };
            // As in Paseo, the person is not told if that failed.
            let _: Result<(), String> = stopped.await;
            let _ = card.update(cx, |card, cx| {
                card.is_stopping = false;
                card.look(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn show_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(daemon) = &self.daemon else { return };
        let status = daemon.status(cx);
        self.is_asking = true;
        cx.spawn_in(window, async move |card, cx| {
            let status = status.await;
            let _ = card.update_in(cx, |card, window, cx| {
                card.is_asking = false;
                let text =
                    status.unwrap_or_else(|why| format!("Failed to fetch daemon status: {why}"));
                let sheet = cx.new(|cx| StatusSheet::new(text, cx));
                let _ = card.shell.update(cx, |shell, cx| {
                    shell.open_sheet(names::DAEMON_STATUS_SHEET, sheet, window, cx);
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn show_log(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = &self.found else { return };
        let log = found.log.clone();
        let sheet = cx.new(|cx| LogSheet::new(log, cx));
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::DAEMON_LOG_SHEET, sheet, window, cx);
        });
    }

    fn button(
        &self,
        (name, label): (Name, &'static str),
        icon: Option<Icon>,
        is_disabled: bool,
        press: Press,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut button = TextButton::new(name, label, Look::Outlined).disabled(is_disabled);
        if let Some(icon) = icon {
            button = button.icon(icon);
        }
        let button = button.draw(self.sizing, window, cx).on_click(press);
        button.into_any_element()
    }

    fn state_row(&self, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let found = self.found.as_ref();
        let state = self.problem.clone().unwrap_or_else(|| {
            let runs = found.is_some_and(|found| found.stage == Stage::Running);
            if runs { "running" } else { "not running" }.into()
        });
        let pid = found.and_then(|found| found.process.as_ref());
        let pid = pid.map_or_else(|| "—".into(), |process| process.pid.to_string());
        let control = div()
            .named(names::DAEMON_STATE)
            .flex()
            .flex_col()
            .items_end()
            .gap(px(2.))
            .text_color(theme.colors.foreground_muted)
            .child(
                div()
                    .text_size(base)
                    .line_height(line(base, window))
                    .child(state),
            )
            .child(
                div()
                    .text_size(small)
                    .line_height(line(small, window))
                    .child(format!("PID {pid}")),
            );
        let texts = Texts::new("Status", "Only the built-in desktop daemon is shown here");
        let control = (control.into_any_element(), Room::Own);
        row(texts, control, self.sizing, theme, window)
    }

    fn manage_row(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const TITLE: &str = "Manage built-in daemon";
        let is_on = self.choices.read(cx).desktop().manages_daemon();
        let turn = cx.listener(move |card, _, window, cx| {
            if is_on {
                card.pause(window, cx);
            } else {
                card.enable(false, cx);
            }
        });
        let turn = (!self.is_managing).then(|| Box::new(turn) as _);
        let name = names::MANAGE_DAEMON;
        let control = switch(name, TITLE, is_on, turn, self.sizing, window, cx);
        let texts = Texts::new(TITLE, "Let Paseo start and stop the built-in daemon");
        let control = (control.into_any_element(), Room::Own);
        row(texts, control, self.sizing, cx.theme(), window)
    }

    fn keep_row(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const TITLE: &str = "Keep daemon running after quit";
        let is_on = self.choices.read(cx).desktop().keeps_daemon();
        let turn = cx.listener(move |card, _, _, cx| {
            card.choices.update(cx, |choices, cx| {
                choices.change_desktop(|own| own.keep_daemon(!is_on), cx);
            });
        });
        let turn = Some(Box::new(turn) as _);
        let name = names::KEEP_DAEMON;
        let control = switch(name, TITLE, is_on, turn, self.sizing, window, cx);
        let texts = Texts::new(TITLE, "Daemon keeps running when you quit Paseo");
        let control = (control.into_any_element(), Room::Own);
        row(texts, control, self.sizing, cx.theme(), window)
    }

    fn log_row(&self, window: &Window, cx: &Context<Self>) -> Div {
        let path = self.found.as_ref().map(|found| found.log.path.clone());
        let path = path.filter(|path| !path.is_empty());
        let copy = path.clone().map(|path| {
            // As in Paseo, nothing tells that it was copied.
            let press: Press = Box::new(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
            });
            let name = (names::COPY_LOG_PATH, "Copy path");
            self.button(name, Some(Icon::Copy), false, press, window, cx)
        });
        let press = cx.listener(|card, _, window, cx| card.show_log(window, cx));
        let open = self.button(
            (names::OPEN_DAEMON_LOG, "Open logs"),
            Some(Icon::FileText),
            self.found.is_none(),
            Box::new(press),
            window,
            cx,
        );
        let buttons = div().flex().flex_wrap().justify_end().gap_2();
        let control = buttons.children(copy).child(open).into_any_element();
        let hint = path.unwrap_or_else(|| "Log path unavailable".into());
        let texts = Texts::new("Log file", hint);
        row(texts, (control, Room::Own), self.sizing, cx.theme(), window)
    }

    fn status_row(&self, window: &Window, cx: &Context<Self>) -> Div {
        let label = if self.is_asking {
            "Loading..."
        } else {
            "View status"
        };
        let press = cx.listener(|card, _, window, cx| card.show_status(window, cx));
        let control = self.button(
            (names::VIEW_DAEMON_STATUS, label),
            Some(Icon::Activity),
            self.is_asking,
            Box::new(press),
            window,
            cx,
        );
        let texts = Texts::new(
            "Full status",
            "Runs `paseo daemon status` and shows the output",
        );
        row(texts, (control, Room::Own), self.sizing, cx.theme(), window)
    }

    fn process_card(&self, found: &Found, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let label = if self.is_stopping {
            "Stopping…"
        } else {
            "Stop daemon"
        };
        let press = cx.listener(|card, _, window, cx| card.stop(window, cx));
        let name = (names::STOP_DAEMON, label);
        let is_disabled = self.is_stopping;
        let control = self.button(name, None, is_disabled, Box::new(press), window, cx);
        let title = if found.is_own {
            "Launched by this Desktop session"
        } else {
            "Attached to an existing daemon"
        };
        let texts = Texts::new(title, found.home.clone());
        let row = row(texts, (control, Room::Own), self.sizing, theme, window);
        rows([row], theme).mt_3()
    }

    fn content(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        if self.found.is_none() && self.problem.is_none() {
            let muted = theme.colors.foreground_muted;
            let turning = spinner(names::DAEMON_LOADING, SpinnerSize::Small, muted);
            return card(theme)
                .flex()
                .items_center()
                .justify_center()
                .py_6()
                .child(turning);
        }
        let all = [
            self.state_row(window, cx),
            self.manage_row(window, cx),
            self.keep_row(window, cx),
            self.log_row(window, cx),
            self.status_row(window, cx),
        ];
        let theme = cx.theme();
        let found = self.found.as_ref();
        let process = found
            .filter(|found| found.process.is_some())
            .map(|found| self.process_card(found, window, cx));
        let small = theme.font_sizes.sm;
        let differs = found.is_some_and(|found| is_other_version(found.version.as_deref()));
        let warning = differs.then(|| {
            div()
                .named(names::DAEMON_VERSION_WARNING)
                .mt_3()
                .py_2()
                .px_3()
                .rounded(radius::LG)
                .border_1()
                .border_color(AMBER)
                .bg(AMBER.alpha(0.12))
                .text_size(small)
                .line_height(line(small, window))
                .text_color(AMBER)
                .child(
                    "App and daemon versions don't match. Update both to the same version for the \
                    best experience.",
                )
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(rows(all, theme))
            .children(process)
            .children(warning)
    }
}

impl Render for LocalDaemonCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.content(window, cx);
        let spoken = "Open advanced daemon settings";
        let name = names::DAEMON_DOCS;
        let more = link_saying(name, ("Advanced settings", spoken), PAGE, None, window, cx);
        let beside = Beside {
            end: Some(more),
            ..Beside::default()
        };
        section_with("Daemon", beside, content, cx.theme(), window).named(names::LOCAL_DAEMON)
    }
}

fn say(problem: &'static str, cx: &mut App) {
    toast::show(Toast::error(problem), cx);
}

fn stop_question(found: &Found, process: &Process) -> Question {
    let whose = if found.is_own {
        "This daemon was launched by this Desktop session."
    } else {
        "This daemon was not launched by this Desktop session."
    };
    let text = format!(
        "{whose}\nHome: {}\nSupervisor PID: {}\nRunning agent work will be interrupted.",
        found.home, process.pid
    );
    Question::new("Stop local daemon?", text, "Stop daemon")
}

fn is_other_version(daemon: Option<&str>) -> bool {
    let plain = |version: &str| {
        let version = version.trim();
        let plain = version.strip_prefix(['v', 'V']).unwrap_or(version);
        plain.to_owned()
    };
    let daemon = daemon.map(plain).filter(|version| !version.is_empty());
    daemon.is_some_and(|daemon| daemon != plain(env!("CARGO_PKG_VERSION")))
}
