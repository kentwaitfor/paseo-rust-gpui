//! A link can lead to an agent that is not in the list, such as an archived one. Its daemon has to say
//! where it works, and this is what there is to see until then.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Empty, FontWeight, Task, Window, div};
use paseo_client::directory::Progress;
use paseo_ui::control::Press;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::{Name, Named};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::{AgentKey, HostId, WorkspaceKey};

use crate::away::{middle, muted, sizing};
use crate::names;
use crate::page_host::Start;
use crate::screens::Screens;
use crate::unreachable::{Reach, buttons};

/// The user followed a link to this agent.
pub(crate) struct Looking {
    agent: AgentKey,
    step: Step,
}

enum Step {
    /// Its daemon is not there.
    Waiting,
    Asked {
        _answer: Task<()>,
    },
    Failed(String),
}

impl Screens {
    /// Opens an agent wherever it works.
    pub(crate) fn follow_agent(
        &mut self,
        agent: AgentKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.hosts.knows(agent.host()) {
            return self.go_to_first_host(window, cx);
        }
        let known = self.agent(&agent);
        if known.is_some_and(|own| own.said.workspace_id.as_deref().is_some_and(is_there)) {
            return self.open_agent(&agent, window, cx);
        }
        (self.selected, self.page, self.away) = (None, None, None);
        self.looking = Some(Looking {
            agent,
            step: Step::Waiting,
        });
        self.uncover_page(window, cx);
        let header = cx.new(|_| Empty);
        self.show_in_shell(Some(header.into()), cx);
        self.show(window, cx);
    }

    /// A page for a new workspace is all there is for a daemon that is not here.
    pub(crate) fn go_to_first_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.hosts.ids().next().cloned();
        self.open_page(first.map(Start::at).unwrap_or_default(), window, cx);
    }

    /// To the workspace that was open last, if it is still there.
    pub(crate) fn go_to_last(
        &mut self,
        host: Option<&HostId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let last = self.last.clone();
        let last = last.filter(|key| host.is_none_or(|host| key.host == *host));
        // It may be there if its daemon did not say yet.
        let is_gone =
            |key: &WorkspaceKey| self.listed(key).is_none() && self.has_all_workspaces(&key.host);
        match last.filter(|key| self.hosts.knows(&key.host) && !is_gone(key)) {
            Some(key) => {
                self.visit(key, window, cx);
                self.show(window, cx);
            }
            None => match host {
                Some(host) => self.open_page(Start::at(host.clone()), window, cx),
                None => self.go_to_first_host(window, cx),
            },
        }
    }

    fn has_all_workspaces(&self, host: &HostId) -> bool {
        self.hosts.told(host).directory.workspaces_progress == Progress::Ready
    }

    /// Asks its daemon once it is there.
    pub(crate) fn follow_looking(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(looking) = &mut self.looking else {
            return;
        };
        let host = looking.agent.host();
        if !self.hosts.told(host).is_connected {
            looking.step = Step::Waiting;
            return;
        }
        let Step::Waiting = looking.step else {
            return;
        };
        let Some(daemon) = self.hosts.daemon(host) else {
            return;
        };
        let answer = daemon.find_agent(looking.agent.id());
        let answer = cx.spawn_in(window, async move |screens, cx| {
            let answer = answer.await.map_err(|why| why.to_string());
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.hear_place(answer, window, cx);
            });
        });
        looking.step = Step::Asked { _answer: answer };
    }

    fn hear_place(
        &mut self,
        workspace: Result<Option<String>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(looking) = &mut self.looking else {
            return;
        };
        let agent = looking.agent.clone();
        match workspace {
            Err(why) => {
                looking.step = Step::Failed(why);
                self.show(window, cx);
            }
            Ok(id) => match id.filter(|id| is_there(id)) {
                Some(id) => {
                    let host = agent.host().clone();
                    let key = WorkspaceKey { host, id };
                    self.open_archived(key, Some(agent.id().to_string()), window, cx);
                }
                None => {
                    self.looking = None;
                    self.go_to_last(Some(agent.host()), window, cx);
                }
            },
        }
    }

    pub(crate) fn draw_looking(
        &self,
        looking: &Looking,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let host = looking.agent.host();
        let told = self.hosts.told(host);
        let name = told.name.clone().unwrap_or_else(|| host.0.clone());
        let page = |name: Name, title: String| {
            let theme = cx.theme();
            let (large, small) = (theme.font_sizes.lg, theme.font_sizes.sm);
            let title = div()
                .text_size(large)
                .line_height(line_height(large, window))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title);
            let texts = texts().child(title);
            let note = move |text: String| {
                muted(cx)
                    .text_size(small)
                    .line_height(line_height(small, window))
                    .child(text)
            };
            (middle(window, cx).gap_4().named(name), texts, note)
        };
        let sign = || {
            spinner(
                names::SPINNER,
                SpinnerSize::Small,
                cx.theme().colors.foreground_muted,
            )
        };
        match (&looking.step, &told.reach) {
            (Step::Failed(why), _) => {
                let (page, texts, note) = page(names::AGENT_FAILED, "Failed to load agent".into());
                let why = note(why.clone()).text_color(cx.theme().colors.destructive);
                let retry: Press = Box::new(cx.listener(|screens, _, window, cx| {
                    if let Some(looking) = &mut screens.looking {
                        looking.step = Step::Waiting;
                    }
                    screens.show(window, cx);
                }));
                let retry = TextButton::new(names::REACH_AGAIN, "Retry", Look::Main)
                    .icon(Icon::RotateCw)
                    .draw(sizing(window), window, cx)
                    .on_click(retry);
                let back = Self::back_button(Look::Outlined, window, cx);
                page.child(texts.child(why))
                    .child(buttons().child(retry).child(back))
                    .into_any_element()
            }
            (Step::Asked { .. }, _) | (Step::Waiting, Reach::Online) => {
                let title = format!("Preparing {name} session...");
                let (page, texts, note) = page(names::AGENT_LOOKED_UP, title);
                let note = note("We will show this agent in a moment.".into());
                page.child(sign())
                    .child(texts.child(note))
                    .into_any_element()
            }
            (Step::Waiting, Reach::Connecting) => {
                let title = format!("Connecting to {name}...");
                let (page, texts, note) = page(names::AGENT_WAITS, title);
                let note = note("We will show this agent once the host is online.".into());
                page.child(sign())
                    .child(texts.child(note))
                    .into_any_element()
            }
            (Step::Waiting, Reach::Refused(refusal)) => {
                Self::draw_refused(host, refusal, window, cx)
            }
            (Step::Waiting, reach @ (Reach::Offline | Reach::Failed(_))) => {
                let (title, status, why) = match reach {
                    Reach::Failed(why) => (format!("Cannot reach {name}"), "Error", Some(why)),
                    _ => (format!("{name} is offline"), "Offline", None),
                };
                let (page, texts, note) = page(names::AGENT_WAITS, title);
                let why =
                    why.map(|why| note(why.clone()).text_color(cx.theme().colors.destructive));
                let texts = texts
                    .child(note(format!("Host status: {status}")))
                    .children(why);
                let retry = Self::retry_button(host, Some(Icon::RotateCw), window, cx);
                page.child(texts)
                    .child(
                        buttons()
                            .child(retry)
                            .child(Self::manage_button(window, cx)),
                    )
                    .into_any_element()
            }
        }
    }
}

fn is_there(id: &str) -> bool {
    !id.trim().is_empty()
}

fn texts() -> gpui::Div {
    crate::away::texts().max_w(gpui::px(420.))
}
