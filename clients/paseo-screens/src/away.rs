//! What there is in place of a workspace that the daemon does not list. It is archived mostly, and
//! can come back from here.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Empty, KeyContext, Stateful, Task, Window, div, px};
use jiff::Timestamp;
use paseo_archive::{Gone, Page, Question, Restorable, Return, Verdict};
use paseo_client::chats::Status;
use paseo_client::directory::Progress;
use paseo_shortcuts::{Action, Press as KeyPress};
use paseo_ui::ago::ago;
use paseo_ui::control::Press;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::overlay;
use paseo_ui::shortcuts::{Answers, MESSAGE_INPUT, TERMINAL, TEXT_FIELD, unless_held};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::{AgentKey, Subject, WorkspaceKey};

use crate::boxes::is_compact;
use crate::daemon::Answer;
use crate::screens::Screens;
use crate::{names, waiting};

/// What a daemon says of a workspace that it does not list.
pub trait KnowsArchived {
    /// Since when it is archived, in milliseconds since 1970. `None` if it is not.
    fn look_up_archived(&self, workspace: &str) -> Answer<Option<i64>>;
    /// Whether it can come back.
    fn inspect_archived(&self, workspace: &str) -> Answer<Verdict>;
}

/// A daemon that is faster than this shows no sign of its work.
const AT_LEAST: Duration = Duration::from_millis(350);
/// How long the workspace may take to have everything that is to see at first.
const AT_MOST: Duration = Duration::from_millis(2500);

pub(crate) struct Away {
    key: WorkspaceKey,
    gone: Gone,
    /// The user brought it back from here.
    is_returning: bool,
    /// The user went on with Tab, so Enter is for what has the focus.
    has_tabbed: bool,
    was_connected: bool,
    questions: Vec<Task<()>>,
    /// Runs while the workspace is there and its contents are not.
    limit: Option<Task<()>>,
    /// Until the time that is to see is another one.
    clock: Option<Task<()>>,
}

impl Away {
    pub(crate) fn is_of(&self, key: &WorkspaceKey) -> bool {
        self.key == *key
    }
}

impl Screens {
    /// The open workspace is not there, and something else is to see.
    pub(crate) fn lacks_workspace(&self) -> bool {
        self.away.is_some() && self.workspace().is_none()
    }

    /// Opens a workspace from the archive, with one of its agents if it had any.
    pub(crate) fn open_archived(
        &mut self,
        key: WorkspaceKey,
        agent: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.visit(key.clone(), window, cx);
        let has_agent = agent.is_some();
        if let Some((tabs, agent)) = self.open_tabs().zip(agent) {
            tabs.go_to(Subject::Agent(agent));
        }
        self.miss(key, has_agent, cx);
        self.show(window, cx);
    }

    /// The daemon does not list the workspace any more, and the user did nothing to it here.
    pub(crate) fn lose(&mut self, key: WorkspaceKey, cx: &mut Context<Self>) {
        if self.away.as_ref().is_none_or(|away| away.key != key) {
            self.miss(key, false, cx);
        }
    }

    fn miss(&mut self, key: WorkspaceKey, has_agent: bool, cx: &mut Context<Self>) {
        let header = cx.new(|_| Empty);
        self.away = Some(Away {
            was_connected: self.hosts.told(&key.host).is_connected,
            key,
            gone: Gone::new(has_agent),
            is_returning: false,
            has_tabbed: false,
            questions: vec![],
            limit: None,
            clock: None,
        });
        self.show_in_shell(Some(header.into()), cx);
    }

    /// Whether the user lost it while it was open. A workspace that is archived here makes room for
    /// a new one.
    pub(crate) fn is_lost(&self, was_there: bool) -> bool {
        self.selected.as_ref().is_some_and(|key| {
            let is_away = self.away.as_ref().is_some_and(|away| away.key == *key);
            self.is_here() && (is_away || was_there && !self.archives.keeps(key, false))
        })
    }

    /// Asks what is not known yet, and makes room for the workspace once it is there.
    pub(crate) fn follow_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.away.is_none()
            && let Some(key) = self.selected.clone().filter(|_| self.is_cut_off())
        {
            self.miss(key, false, cx);
        }
        let is_open =
            |key: &WorkspaceKey| self.page.is_none() && self.selected.as_ref() == Some(key);
        let Some(away) = self.away.as_ref() else {
            return;
        };
        if !is_open(&away.key) {
            self.away = None;
            return;
        }
        if self.workspace().is_some() {
            if self.has_arrived() {
                self.arrive(cx);
            } else {
                self.limit_arrival(window, cx);
            }
            return;
        }
        self.ask_about_away(window, cx);
        self.follow_time(window, cx);
    }

    /// The workspace comes with everything at once, and not piece by piece.
    fn has_arrived(&self) -> bool {
        let Some(away) = &self.away else { return false };
        if !away.is_returning {
            return true;
        }
        let is_loaded = |agent: AgentKey| {
            let chat = self.chat_of(&agent);
            chat.is_some_and(|chat| matches!(chat.status, Status::Ready | Status::Failed(_)))
        };
        !away.gone.is_coming_back()
            && self.hosts.told(&away.key.host).directory.agents_progress == Progress::Ready
            && self.shown_agent().is_none_or(is_loaded)
    }

    /// A chat has something new, which may be all that was missing.
    pub(crate) fn hear_arrival(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.away.is_some() && self.workspace().is_some() && self.has_arrived() {
            self.show(window, cx);
        }
    }

    fn arrive(&mut self, cx: &mut Context<Self>) {
        self.away = None;
        // Its daemon may be another one than when it was opened.
        self.make_explorer(cx);
        self.show_in_shell(Some(self.header.clone().into()), cx);
    }

    fn limit_arrival(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(away) = &mut self.away else { return };
        if away.gone.is_coming_back() || away.limit.is_some() {
            return;
        }
        let timer = cx.background_executor().timer(AT_MOST);
        away.limit = Some(cx.spawn_in(window, async move |screens, cx| {
            timer.await;
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.arrive(cx);
                screens.show(window, cx);
            });
        }));
    }

    fn ask_about_away(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(away) = &mut self.away else { return };
        let told = self.hosts.told(&away.key.host);
        let (help, is_connected) = (told.archive.help(), told.is_connected);
        if is_connected && !away.was_connected {
            away.gone.reconnected();
        }
        away.was_connected = is_connected;
        let daemon = self.hosts.daemon(&away.key.host);
        let Some(daemon) = daemon.filter(|_| is_connected) else {
            return;
        };
        away.questions.retain(|task| !task.is_ready());
        while let Some(question) = away.gone.take_question(help) {
            let id = &away.key.id;
            away.questions.push(match question {
                Question::LookUp => {
                    let answer = daemon.look_up_archived(id);
                    Self::hear_away(answer, Gone::looked_up, window, cx)
                }
                Question::Inspect => {
                    let answer = daemon.inspect_archived(id);
                    Self::hear_away(answer, Gone::inspected, window, cx)
                }
            });
        }
    }

    /// It lasts no longer than what it is for.
    fn hear_away<T: 'static>(
        answer: Answer<T>,
        take: fn(&mut Gone, Result<T, String>),
        window: &Window,
        cx: &Context<Self>,
    ) -> Task<()> {
        cx.spawn_in(window, async move |screens, cx| {
            let answer = answer.await.map_err(|why| why.to_string());
            let _ = screens.update_in(cx, |screens, window, cx| {
                if let Some(away) = &mut screens.away {
                    take(&mut away.gone, answer);
                    screens.show(window, cx);
                }
            });
        })
    }

    fn follow_time(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = (self.clock)(cx);
        let Some(away) = &mut self.away else { return };
        let at = away.gone.archived_at();
        let at = at.and_then(|at| Timestamp::from_millisecond(at).ok());
        let rest = at.and_then(|at| ago(at, &now).1);
        away.clock = rest.map(|rest| {
            let timer = cx.background_executor().timer(rest);
            cx.spawn_in(window, async move |screens, cx| {
                timer.await;
                let _ = screens.update_in(cx, |screens, window, cx| {
                    screens.follow_time(window, cx);
                    cx.notify();
                });
            })
        });
    }

    /// Enter brings the workspace back. Whatever opened the page often has the focus still, but Enter
    /// is not for that.
    pub(crate) fn hear_enter(
        &mut self,
        press: &KeyPress,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_other =
            !matches!(press.key.as_str(), "Enter" | "Tab") || press.ctrl || press.alt || press.meta;
        if cfg!(target_os = "ios") || is_other || !self.waits_for_enter(window, cx) {
            return false;
        }
        let Some(away) = &mut self.away else {
            return false;
        };
        if press.key == "Tab" {
            away.has_tabbed = true;
            return false;
        }
        let writes = |context: &KeyContext| {
            [TEXT_FIELD, MESSAGE_INPUT, TERMINAL]
                .iter()
                .any(|own| context.contains(own))
        };
        let is_for_other = away.has_tabbed && window.focused(cx).is_some();
        if press.shift || is_for_other || window.context_stack().iter().any(writes) {
            return false;
        }
        let screens = cx.weak_entity();
        unless_held(window, cx, move |window, cx| {
            // The app may be closing.
            let _ = screens.update(cx, |screens, cx| screens.bring_workspace_back(window, cx));
        });
        true
    }

    /// Not while anything is above it.
    fn waits_for_enter(&self, window: &Window, cx: &App) -> bool {
        let page = self.away.as_ref().map(|away| {
            let help = self.hosts.told(&away.key.host).archive.help();
            away.gone.page(help)
        });
        let is_free = self
            .shell
            .upgrade()
            .is_some_and(|shell| shell.read(cx).can_run(Action::ToggleSidebar, window, cx));
        matches!(
            page,
            Some(Page::Archived(_, Return::Possible | Return::Failed(_)))
        ) && self.lacks_workspace()
            && is_free
            && !overlay::is_open(cx)
            && !self.finding.view.read(cx).is_open()
    }

    fn bring_workspace_back(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(away) = &mut self.away else { return };
        let is_connected = self.hosts.told(&away.key.host).is_connected;
        let Some(daemon) = self.hosts.daemon(&away.key.host).cloned() else {
            return;
        };
        if !is_connected || !away.gone.bring_back() {
            return;
        }
        away.is_returning = true;
        let key = away.key.clone();
        let timer = cx.background_executor().timer(AT_LEAST);
        cx.spawn_in(window, async move |screens, cx| {
            timer.await;
            let answer = daemon.restore_workspace(&key.id).await;
            let answer = answer.map_err(|why| why.to_string());
            let _ = screens.update_in(cx, |screens, window, cx| {
                // The user may have gone elsewhere, and hears nothing of it then.
                let away = screens.away.as_mut().filter(|away| away.key == key);
                if let Some(away) = away {
                    away.is_returning = answer.is_ok();
                    away.gone.came_back(answer);
                    screens.show(window, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// To where the user was before, if that is still there.
    pub(crate) fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = {
            let mut visited = self.switching.visited();
            visited.find(|key| self.listed(key).is_some()).cloned()
        };
        match before {
            Some(key) => {
                self.visit(key, window, cx);
                self.show(window, cx);
            }
            None => self.go_home(window, cx),
        }
    }

    pub(crate) fn draw_away(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let away = self.away.as_ref()?;
        let told = self.hosts.told(&away.key.host);
        let name = told.name.clone();
        let name = name.unwrap_or_else(|| away.key.host.0.clone());
        if !told.is_connected && !away.is_returning {
            return Some(Self::draw_unreachable(
                &away.key.host,
                &told.reach,
                &name,
                window,
                cx,
            ));
        }
        Some(match away.gone.page(told.archive.help()) {
            Page::Loading => waiting::loading(names::WORKSPACE_LOADING, "Loading workspace", cx)
                .into_any_element(),
            Page::Missing => Self::unavailable("Workspace unavailable", name, window, cx),
            Page::NeedsUpdate => {
                let title = "Update your host to unarchive this workspace";
                Self::unavailable(title, name, window, cx)
            }
            Page::TooNew => {
                let why = "Update Paseo to unarchive this workspace.".into();
                Self::unavailable("Workspace unavailable", why, window, cx)
            }
            Page::Impossible(why) => Self::unavailable("Workspace unavailable", why, window, cx),
            Page::Failed(why) => Self::failed(why, window, cx),
            Page::Archived(own, back) => self.archived_page(away, own, back, window, cx),
        })
    }

    fn unavailable(
        title: &'static str,
        why: String,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let texts = texts()
            .child(title)
            .child(muted(cx).child(why).named(names::AWAY_REASON));
        middle(window, cx)
            .gap_3()
            .child(texts)
            .child(Self::back_button(Look::Main, window, cx))
            .named(names::AWAY)
            .into_any_element()
    }

    pub(crate) fn back_button(
        look: Look,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let press: Press = Box::new(cx.listener(|screens, _, window, cx| {
            screens.go_back(window, cx);
        }));
        TextButton::new(names::AWAY_BACK, "Back", look)
            .icon(Icon::ArrowLeftToLine)
            .draw(sizing(window), window, cx)
            .on_click(press)
    }

    fn failed(why: String, window: &Window, cx: &Context<Self>) -> AnyElement {
        let press: Press = Box::new(cx.listener(|screens, _, window, cx| {
            if let Some(away) = &mut screens.away {
                away.gone.retry();
                screens.show(window, cx);
            }
        }));
        let retry = TextButton::new(names::AWAY_RETRY, "Retry", Look::Main)
            .icon(Icon::RotateCw)
            .draw(sizing(window), window, cx)
            .on_click(press);
        let buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap_2()
            .child(retry)
            .child(Self::back_button(Look::Outlined, window, cx));
        middle(window, cx)
            .gap_3()
            .child(
                texts()
                    .child("Couldn't check workspace")
                    .child(problem(why, cx)),
            )
            .child(buttons)
            .named(names::AWAY)
            .into_any_element()
    }

    fn archived_page(
        &self,
        away: &Away,
        own: Restorable,
        back: Return,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (colors, sizes) = (&theme.colors, &theme.font_sizes);
        let label = match back {
            Return::Possible => "Unarchive",
            Return::Going => "Unarchiving...",
            Return::Failed(_) => "Retry",
        };
        let press: Press = Box::new(
            cx.listener(|screens, _, window, cx| screens.bring_workspace_back(window, cx)),
        );
        let button = TextButton::new(names::UNARCHIVE_WORKSPACE, label, Look::Main)
            .icon(Icon::ArchiveRestore)
            .running(back == Return::Going);
        // A phone takes no key either.
        let button = if cfg!(target_os = "ios") {
            button
        } else {
            button.keys("⏎")
        };
        let at = away.gone.archived_at();
        let at = at.and_then(|at| Timestamp::from_millisecond(at).ok());
        let time = at.map_or_else(
            || "Archived".to_owned(),
            |at| format!("Archived {}", ago(at, &(self.clock)(cx)).0),
        );
        let texts = texts()
            .child(
                div()
                    .named(names::AWAY_NAME)
                    .max_w_full()
                    .line_clamp(3)
                    .text_size(sizes.lg)
                    .line_height(line_height(sizes.lg, window))
                    .child(own.name),
            )
            .child(muted(cx).child(time).named(names::AWAY_TIME))
            .children(own.branch.map(|branch| {
                div()
                    .named(names::AWAY_BRANCH)
                    .max_w_full()
                    .mt_2()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .text_size(sizes.sm)
                    .line_height(line_height(sizes.sm, window))
                    .child(muted(cx).flex_none().child("Branch"))
                    .child(div().min_w_0().truncate().child(branch))
            }))
            .children(match back {
                Return::Failed(why) => Some(problem(why, cx)),
                Return::Possible | Return::Going => None,
            });
        let glyph = Icon::Archive.draw_with(1.25, px(40.));
        middle(window, cx)
            .gap_8()
            .child(glyph.text_color(colors.foreground_muted))
            .child(texts)
            .child(button.draw(sizing(window), window, cx).on_click(press))
            .named(names::AWAY)
            .into_any_element()
    }
}

pub(crate) fn sizing(window: &Window) -> Sizing {
    if is_compact(window) {
        Sizing::Touch
    } else {
        Sizing::Pointer
    }
}

pub(crate) fn middle(window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .size_full()
        .px_6()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .text_color(theme.colors.foreground)
        .text_size(theme.font_sizes.base)
        .line_height(line_height(theme.font_sizes.base, window))
}

pub(crate) fn texts() -> Div {
    div()
        .max_w(px(520.))
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .text_center()
}

pub(crate) fn muted(cx: &App) -> Div {
    div().text_color(cx.theme().colors.foreground_muted)
}

pub(crate) fn problem(why: String, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let line = (f32::from(theme.font_sizes.base) * 1.4).round();
    div()
        .named(names::AWAY_PROBLEM)
        .max_w_full()
        .line_height(px(line))
        .text_color(theme.colors.destructive)
        .child(why)
}
