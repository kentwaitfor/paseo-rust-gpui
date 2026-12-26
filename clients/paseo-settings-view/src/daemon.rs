//! The daemon of a host: how it is reached, what it does with its agents, and its restart.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, SharedString, WeakEntity, Window, div, px};
use paseo_hosts::place;
use paseo_settings::host::{Change, HostSettings, Phase, Resume, Runtime};
use paseo_ui::alert::{Alert, Kind, Size};
use paseo_ui::card::{Room, Texts, line, row, rows, section};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::question::{Question, ask};
use paseo_ui::shell::Shell;
use paseo_ui::switch::switch;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};

use crate::host::{Host, Reach, Updates};
use crate::hosts::{Known, draw_problem};
use crate::local_daemon::LocalDaemonCard;
use crate::names;
use crate::resume_sheet::ResumeSheet;
use crate::tools::HostStore;

/// One of the switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turned {
    Resume,
    Release,
}

/// What came of the last press on "Update".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Update {
    #[default]
    None,
    Running(Phase),
    /// The version that runs now.
    Done(SharedString),
    Failed(SharedString),
}

/// What is on its way or was said, until the person leaves the page.
#[derive(Default)]
struct Doing {
    changing: Option<Turned>,
    problem: Option<(Turned, SharedString)>,
    is_restarting: bool,
    restart_problem: Option<SharedString>,
    update: Update,
}

pub(crate) struct DaemonPage {
    shell: WeakEntity<Shell>,
    store: Option<Rc<dyn HostStore>>,
    host: Option<Host>,
    known: Option<Known>,
    local: Entity<LocalDaemonCard>,
    runtime: Runtime,
    doing: Doing,
    /// Counts what [`Doing`] stands for, so that an answer that comes too late changes nothing.
    visit: usize,
    sizing: Sizing,
}

impl DaemonPage {
    pub(crate) fn new(
        shell: &Entity<Shell>,
        local: Entity<LocalDaemonCard>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&local, |_, _, cx| cx.notify()).detach();
        Self {
            shell: shell.downgrade(),
            store: None,
            host: None,
            known: None,
            local,
            runtime: Runtime::default(),
            doing: Doing::default(),
            visit: 0,
            sizing: Sizing::Pointer,
        }
    }

    /// For another host.
    pub(crate) fn set_store(&mut self, store: Option<Rc<dyn HostStore>>, cx: &mut Context<Self>) {
        self.store = store;
        self.runtime = Runtime::default();
        self.start_over(cx);
    }

    /// The host that the page is about.
    pub(crate) fn about(&self) -> Option<&paseo_hosts::ServerId> {
        self.known.as_ref().map(|known| &known.id)
    }

    pub(crate) fn set_host(
        &mut self,
        host: Option<Host>,
        known: Option<Known>,
        cx: &mut Context<Self>,
    ) {
        (self.host, self.known) = (host, known);
        cx.notify();
    }

    pub(crate) fn set_settings(&mut self, settings: &HostSettings, cx: &mut Context<Self>) {
        self.runtime.clone_from(&settings.runtime);
        cx.notify();
    }

    pub(crate) const fn fit(&mut self, sizing: Sizing) {
        self.sizing = sizing;
    }

    /// Forgets what is on its way, which goes on without the page.
    pub(crate) fn start_over(&mut self, cx: &mut Context<Self>) {
        self.visit += 1;
        self.doing = Doing::default();
        cx.notify();
    }

    fn is_online(&self) -> bool {
        self.host
            .as_ref()
            .is_some_and(|host| host.reach == Reach::Online)
    }

    /// Changes [`Doing`] if the person is still on the page.
    fn heard(page: &WeakEntity<Self>, visit: usize, cx: &mut App, hear: impl FnOnce(&mut Doing)) {
        let _ = page.update(cx, |page, cx| {
            if page.visit == visit {
                hear(&mut page.doing);
                cx.notify();
            }
        });
    }

    fn turn(&mut self, turned: Turned, change: Change, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        let changed = store.change(change, cx);
        self.doing.changing = Some(turned);
        self.doing.problem = None;
        let visit = self.visit;
        cx.spawn(async move |page, cx| {
            let changed = changed.await;
            cx.update(|cx| {
                Self::heard(&page, visit, cx, |doing| {
                    doing.changing = None;
                    doing.problem = changed.err().map(|why| (turned, why.into()));
                });
            });
        })
        .detach();
        cx.notify();
    }

    fn edit_prompt(&self, prompt: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let sheet = cx.new(|cx| ResumeSheet::new(prompt, store, window, cx));
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::RESUME_SHEET, sheet, window, cx);
        });
    }

    fn restart(&mut self, closes_terminals: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(store), Some(host)) = (self.store.clone(), &self.host) else {
            return;
        };
        let title = format!("Restart {}", host.label);
        let (text, yes) = if closes_terminals {
            (
                "This will restart the daemon and close every terminal on it, ending the programs \
                running in them. The app will reconnect automatically.",
                CLOSE_TERMINALS,
            )
        } else {
            (
                "This will restart the daemon. Agents running on it will keep going; the app will \
                reconnect automatically.",
                "Restart",
            )
        };
        let answer = ask(Question::new(title, text, yes), window, cx);
        let visit = self.visit;
        cx.spawn(async move |page, cx| {
            if !answer.await {
                return;
            }
            let restarted = cx.update(|cx| {
                Self::heard(&page, visit, cx, |doing| {
                    doing.is_restarting = true;
                    doing.restart_problem = None;
                });
                store.restart(closes_terminals, cx)
            });
            let restarted = restarted.await;
            cx.update(|cx| {
                Self::heard(&page, visit, cx, |doing| {
                    doing.is_restarting = false;
                    doing.restart_problem = restarted.err().map(Into::into);
                });
            });
        })
        .detach();
    }

    fn update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(store), Some(host)) = (self.store.clone(), &self.host) else {
            return;
        };
        let text = "This will update the daemon to the latest version and restart it. Running \
            agents will be briefly interrupted.";
        let question = Question::new(format!("Update {}", host.label), text, "Update");
        let answer = ask(question, window, cx);
        let visit = self.visit;
        cx.spawn(async move |page, cx| {
            if !answer.await {
                return;
            }
            let own = page.clone();
            let tell = Rc::new(move |phase, cx: &mut App| {
                Self::heard(&own, visit, cx, |doing| {
                    doing.update = Update::Running(phase);
                });
            });
            let updated = cx.update(|cx| {
                tell(Phase::Starting, cx);
                store.update(tell, cx)
            });
            let updated = updated.await;
            cx.update(|cx| {
                Self::heard(&page, visit, cx, |doing| {
                    doing.update = match updated {
                        Ok(version) => Update::Done(version.into()),
                        Err(why) => Update::Failed(why.into()),
                    };
                });
            });
        })
        .detach();
    }

    fn badges(known: &Known, window: &Window, theme: &Theme) -> impl IntoElement + use<> {
        let small = theme.font_sizes.sm;
        let signals = &theme.colors.signals;
        let has_failed = known.reach == Reach::Offline && known.problem.is_some();
        let (label, color, dot, tint) = match known.reach {
            Reach::Online => (
                "Online",
                signals.status_success,
                signals.status_dot_success,
                signals.status_success_tint,
            ),
            Reach::Offline if has_failed => (
                "Error",
                signals.status_danger,
                signals.status_dot_danger,
                signals.status_danger_tint,
            ),
            Reach::Connecting | Reach::Offline => (
                if known.reach == Reach::Connecting {
                    "Connecting"
                } else {
                    "Offline"
                },
                signals.status_warning,
                signals.status_dot_warning,
                signals.status_warning_tint,
            ),
        };
        let pill = || {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .px_2()
                .rounded(radius::FULL)
                .border_1()
                .text_size(small)
                .line_height(line(small, window))
        };
        let status = pill()
            .py(px(3.))
            .border_color(gpui::transparent_black())
            .bg(tint)
            .text_color(color)
            .child(div().size(px(6.)).rounded(radius::FULL).bg(dot))
            .child(label);
        let muted = theme.colors.foreground_muted;
        let plain = || {
            pill()
                .py_1()
                .min_w_0()
                .border_color(theme.colors.border)
                .bg(theme.colors.surface3)
                .text_color(muted)
        };
        let way = known.active().map(|way| {
            let glyph = Icon::Monitor.draw(icon::SM, Sizing::Pointer);
            let place = place(&way.connection);
            plain()
                .child(glyph.text_color(muted))
                .child(div().min_w_0().truncate().child(place))
        });
        let version = known.short_version().map(|version| plain().child(version));
        div()
            .named(names::DAEMON_IDENTITY)
            .mb_6()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(status)
            .children(way)
            .children(version)
    }

    fn problem_of(&self, turned: Turned) -> Option<SharedString> {
        let problem = self.doing.problem.as_ref();
        problem
            .filter(|(of, _)| *of == turned)
            .map(|(_, why)| why.clone())
    }

    fn resume(&self, resume: &Resume, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const TITLE: &str = "Resume agents after restart";
        let is_on = resume.is_on;
        let is_changing = self.doing.changing == Some(Turned::Resume);
        let prompt = resume.prompt.clone();
        let edit = TextButton::new(names::EDIT_RESUME, "Edit", Look::Outlined)
            .disabled(!is_on || is_changing)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(move |this, _, window, cx| {
                this.edit_prompt(prompt.clone(), window, cx);
            })));
        let turn = cx.listener(move |this, _, _, cx| {
            this.turn(Turned::Resume, Change::Resume(!is_on), cx);
        });
        let turn = (!is_changing).then(|| Box::new(turn) as _);
        let name = names::RESUME_SWITCH;
        let control = switch(name, TITLE, is_on, turn, self.sizing, window, cx);
        let control = div()
            .flex()
            .items_center()
            .gap_3()
            .child(edit)
            .child(control);
        let texts = Texts {
            info: Some((
                names::info_of(&names::RESUME_ROW),
                "Reopen agents that were working when the host stopped and send the resume prompt. \
                Applies after graceful restarts and crashes.",
            )),
            problem: self.problem_of(Turned::Resume),
            ..Texts::new(TITLE, "Continue interrupted work automatically.")
        };
        let control = (control.into_any_element(), Room::Own);
        let row = row(texts, control, self.sizing, cx.theme(), window);
        div().child(row.named(names::RESUME_ROW))
    }

    fn release(&self, is_on: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const TITLE: &str = "Release idle agents";
        let is_changing = self.doing.changing == Some(Turned::Release);
        let turn = cx.listener(move |this, _, _, cx| {
            this.turn(Turned::Release, Change::ReleaseIdle(!is_on), cx);
        });
        let turn = (!is_changing).then(|| Box::new(turn) as _);
        let name = names::RELEASE_SWITCH;
        let control = switch(name, TITLE, is_on, turn, self.sizing, window, cx);
        let texts = Texts {
            info: Some((
                names::info_of(&names::RELEASE_ROW),
                "Stops the agent's process while keeping its conversation. Send a message to \
                resume.\n\nActive work, pending notifications, and provider safety checks prevent \
                cleanup.",
            )),
            problem: self.problem_of(Turned::Release),
            ..Texts::new(TITLE, "Free up memory after an hour of inactivity.")
        };
        let control = (control.into_any_element(), Room::Own);
        let row = row(texts, control, self.sizing, cx.theme(), window);
        div().child(row.named(names::RELEASE_ROW))
    }

    fn runtime(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let Runtime {
            resume,
            releases_idle,
        } = self.runtime.clone();
        let resume = resume.map(|resume| self.resume(&resume, window, cx));
        let release = releases_idle.map(|is_on| self.release(is_on, window, cx));
        let all: Vec<_> = resume.into_iter().chain(release).collect();
        let theme = cx.theme();
        (!all.is_empty()).then(|| section("Agent runtime", rows(all, theme), theme, window))
    }

    fn updates(&self, host: &Host, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let update = &self.doing.update;
        if host.updates == Updates::No && !matches!(update, Update::Done(_)) {
            return None;
        }
        let is_managed = host.updates == Updates::ByDesktopApp;
        let hint = if is_managed {
            "This daemon is managed by Paseo Desktop. Update Paseo Desktop on the host."
        } else {
            "Update the daemon to the latest version and restart it"
        };
        let label = match update {
            Update::Running(Phase::Starting) => "Preparing update...",
            Update::Running(Phase::Downloading) => "Downloading packages...",
            Update::Running(Phase::Installing) => "Installing...",
            Update::Running(Phase::Complete) => "Update complete, restarting...",
            Update::None | Update::Done(_) | Update::Failed(_) => "Update",
        };
        let is_running = matches!(update, Update::Running(_));
        let button = TextButton::new(names::UPDATE_DAEMON, label, Look::Outlined)
            .icon(Icon::ArrowUpToLine)
            .disabled(is_managed || is_running || !self.is_online())
            .draw(self.sizing, window, cx)
            .on_click(Box::new(
                cx.listener(|this, _, window, cx| this.update(window, cx)),
            ));
        let theme = cx.theme();
        let control = (button.into_any_element(), Room::Own);
        let texts = Texts::new("Update daemon", hint);
        let update_row = row(texts, control, self.sizing, theme, window);
        let told = match update {
            Update::Done(version) => Some(
                Alert::new(
                    names::UPDATE_DONE,
                    (Kind::Success, Size::Small),
                    format!("Worker updated to {version}"),
                    "The running supervisor retains its original code. Its launcher must stop and \
                    start it to refresh the supervisor.",
                )
                .draw(window, cx),
            ),
            Update::Failed(why) => Some(
                Alert::new(
                    names::UPDATE_PROBLEM,
                    (Kind::Error, Size::Small),
                    "Update failed",
                    format!("Failed to update the daemon: {why}"),
                )
                .draw(window, cx)
                .mx_4()
                .mb_4(),
            ),
            Update::None | Update::Running(_) => None,
        };
        let update_row = div().child(update_row);
        let all = [update_row]
            .into_iter()
            .chain(told.map(|told| div().child(told)));
        Some(div().child(rows(all, theme).named(names::UPDATE_CARD)))
    }

    fn danger(&self, host: &Host, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let is_disabled = self.doing.is_restarting || !self.is_online();
        let label = if self.doing.is_restarting {
            "Restarting..."
        } else {
            "Restart"
        };
        let button = TextButton::new(names::RESTART_DAEMON, label, Look::Outlined)
            .icon(Icon::RotateCw)
            .disabled(is_disabled)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, window, cx| {
                this.restart(false, window, cx);
            })));
        let texts = Texts::new(
            "Restart daemon",
            "Restarts the daemon process. The app will reconnect automatically",
        );
        let control = (button.into_any_element(), Room::Own);
        let restart = row(texts, control, self.sizing, theme, window);
        let close = host.keeps_terminals.then(|| {
            let button = TextButton::new(names::RESTART_AND_CLOSE, CLOSE_TERMINALS, Look::Outlined)
                .disabled(is_disabled)
                .draw(self.sizing, window, cx)
                .on_click(Box::new(cx.listener(|this, _, window, cx| {
                    this.restart(true, window, cx);
                })));
            let hint = "Restart and also close every terminal running on this host.";
            let control = (button.into_any_element(), Room::Own);
            row(Texts::hint(hint), control, self.sizing, theme, window)
        });
        let problem = self.doing.restart_problem.clone().map(|why| {
            let kind = (Kind::Error, Size::Small);
            let alert = Alert::new(names::RESTART_PROBLEM, kind, "Error", why);
            div().child(alert.draw(window, cx).mx_4().mb_4())
        });
        let all = [restart].into_iter().chain(close).chain(problem);
        let card = rows(all, theme).named(names::RESTART_CARD);
        section("Danger zone", card, theme, window)
    }
}

const CLOSE_TERMINALS: &str = "Restart and close terminals";

impl Render for DaemonPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().flex().flex_col();
        let Some(host) = self.host.clone() else {
            return page;
        };
        let runtime = self.is_online().then(|| self.runtime(window, cx)).flatten();
        let theme = cx.theme();
        let badges = self
            .known
            .as_ref()
            .map(|known| Self::badges(known, window, theme));
        let problem = self
            .known
            .as_ref()
            .and_then(|known| draw_problem(known, &self.shell, window, cx));
        let is_local = self.local.read(cx).is_host(&host.id);
        let local = is_local.then(|| {
            self.local.update(cx, |local, _| local.fit(self.sizing));
            self.local.clone()
        });
        let updates = (!is_local)
            .then(|| self.updates(&host, window, cx))
            .flatten();
        page.children(badges)
            .children(problem)
            .children(local)
            .children(updates)
            .children(runtime)
            .child(self.danger(&host, window, cx))
    }
}
