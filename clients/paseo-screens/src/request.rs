//! The pull request of the workspace's branch, in the explorer.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Subscription, Task, Window};
use paseo_attachments::{Body, Part};
use paseo_client::checkouts::checks::{About, Telling};
use paseo_pull_request::{Check, ForChat, ForChatKind, Number};
use paseo_pull_request_view::{Jobs, Panel, PanelEvent, Shown, Told};

use crate::explorer::Wanted;
use crate::repository::{Repository, Watcher};
use crate::screens::Clock;

/// How long to wait before the jobs of a pipeline that still runs are asked for again.
const AGAIN: Duration = Duration::from_secs(15);
/// The waits after a failure, before the user hears of it.
const RETRIES: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// Of which merge request the jobs are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pipeline {
    id: u64,
    request: Number,
}

pub(crate) struct RequestPane {
    repository: Entity<Repository>,
    panel: Entity<Panel>,
    clock: Clock,
    is_seen: bool,
    /// Those of the pipeline that they belong to.
    jobs: (Option<Pipeline>, Jobs),
    pipeline_runs: bool,
    /// For as long as somebody sees them.
    asking: Option<Task<()>>,
    _hearing: [Subscription; 2],
}

impl RequestPane {
    pub(crate) fn new(
        repository: Entity<Repository>,
        clock: Clock,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let panel = cx.new(|cx| Panel::new(window, cx));
        let mut pane = Self {
            _hearing: [
                cx.observe(&repository, |pane, _, cx| pane.tell(cx)),
                cx.subscribe(&panel, |pane, _, event, cx| pane.hear(event, cx)),
            ],
            repository,
            panel,
            clock,
            is_seen: false,
            jobs: (None, Jobs::Nothing),
            pipeline_runs: false,
            asking: None,
        };
        pane.tell(cx);
        pane
    }

    /// What people wrote is only followed while somebody sees it.
    pub(crate) fn follow(&mut self, is_seen: bool, cx: &mut Context<Self>) {
        self.is_seen = is_seen;
        self.repository.update(cx, |repository, cx| {
            repository.watch(Watcher::Request, is_seen, cx);
        });
        self.tell(cx);
    }

    fn hear(&mut self, event: &PanelEvent, cx: &mut Context<Self>) {
        match event {
            PanelEvent::Refresh => self.repository.update(cx, |own, cx| own.refresh(cx)),
            PanelEvent::Open(url) => cx.open_url(url),
            PanelEvent::ShowsChecks(_) => self.ask(cx),
            PanelEvent::Explain(check) => self.explain(check, cx),
            PanelEvent::Add(parts) => cx.emit(Wanted::Attach(parts.iter().map(part).collect())),
        }
    }

    fn tell(&mut self, cx: &mut Context<Self>) {
        let told = self.told(cx);
        let pipeline = match &told.shown {
            Shown::Request { request, .. } => request.pipeline.as_ref().map(|pipeline| {
                self.pipeline_runs = pipeline.is_active();
                Pipeline {
                    id: pipeline.id,
                    request: request.number,
                }
            }),
            Shown::Loading | Shown::Failed | Shown::Nothing => None,
        };
        if self.jobs.0 != pipeline {
            self.jobs = (pipeline, Jobs::Nothing);
            self.asking = None;
        }
        self.show(cx);
        self.ask(cx);
    }

    fn told(&self, cx: &App) -> Told {
        let now = (self.clock)(cx).timestamp().as_millisecond();
        #[expect(clippy::cast_precision_loss)] // It stays exact for ages.
        let mut told = self.repository.read(cx).told_request(now as f64);
        // A daemon that only knows GitHub has no pipelines.
        let knows_pipelines = self.repository.read(cx).can().use_other_forges;
        told.jobs = knows_pipelines.then(|| self.jobs.1.clone());
        told.takes_chat = true;
        told.explains_checks = match self.repository.read(cx).can().tell_checks {
            Telling::All => true,
            Telling::OnGitHub => self.repository.read(cx).is_on_github(),
            Telling::Nothing => false,
        };
        told
    }

    fn show(&self, cx: &mut Context<Self>) {
        let told = self.told(cx);
        self.panel.update(cx, |panel, cx| panel.tell(told, cx));
    }

    /// What more there is goes into the text for the agent. Without it, the text still goes.
    fn explain(&self, check: &Check, cx: &mut Context<Self>) {
        let told = self.told(cx);
        let Shown::Request { request, .. } = told.shown else {
            return;
        };
        let about = About {
            check: check.runs.check,
            workflow: check.runs.workflow,
            repository: request.owner.clone().zip(request.repository.clone()),
            request: request.number.0,
            asks_older: self.repository.read(cx).can().tell_checks == Telling::OnGitHub,
        };
        let answer = self
            .repository
            .update(cx, |own, cx| own.tell_check(about, cx));
        let (panel, key) = (self.panel.downgrade(), check.key());
        cx.spawn(async move |_, cx| {
            let details = answer.await.ok().flatten();
            // The user may be in another workspace by now.
            let _ = panel.update(cx, |panel, cx| panel.explain(&key, details.as_ref(), cx));
        })
        .detach();
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let repository = self.repository.read(cx);
        let can = repository.can();
        let can = can.use_other_forges && can.tell_checks == Telling::All;
        let is_seen = self.is_seen && self.panel.read(cx).shows_checks();
        let wants = can && is_seen && repository.is_connected();
        let Some(pipeline) = self.jobs.0.filter(|_| wants) else {
            self.asking = None;
            if matches!(self.jobs.1, Jobs::Loading) {
                self.show_jobs(Jobs::Nothing, cx);
            }
            return;
        };
        if self.asking.is_some() {
            return;
        }
        // Those of a pipeline that is over stay the same.
        let is_known = matches!(self.jobs.1, Jobs::Known(_)) && !self.pipeline_runs;
        let own = cx.weak_entity();
        self.asking = Some(cx.spawn(async move |_, cx| {
            let mut is_wanted = !is_known;
            loop {
                if is_wanted && Self::load(&own, pipeline, cx).await.is_err() {
                    return;
                }
                cx.background_executor().timer(AGAIN).await;
                match own.read_with(cx, |pane, _| pane.pipeline_runs) {
                    Ok(runs) => is_wanted = runs,
                    Err(_) => return,
                }
            }
        }));
    }

    /// Fails only if the pane is gone.
    async fn load(
        own: &gpui::WeakEntity<Self>,
        pipeline: Pipeline,
        cx: &mut gpui::AsyncApp,
    ) -> Result<(), ()> {
        let gone = |_| ();
        own.update(cx, |pane, cx| {
            if !matches!(pane.jobs.1, Jobs::Known(_)) {
                pane.show_jobs(Jobs::Loading, cx);
            }
        })
        .map_err(gone)?;
        let mut waits = RETRIES.into_iter();
        loop {
            let asked = own.update(cx, |pane, cx| {
                let repository = pane.repository.clone();
                let about = About {
                    check: Some(pipeline.id),
                    request: pipeline.request.0,
                    ..About::default()
                };
                repository.update(cx, |own, cx| own.tell_check(about, cx))
            });
            let jobs = match (asked.map_err(gone)?.await, waits.next()) {
                (Ok(details), _) => {
                    let pipeline = details.and_then(|details| details.pipeline.flatten());
                    pipeline.map_or(Jobs::Nothing, |pipeline| {
                        Jobs::Known(pipeline.stages.unwrap_or_default())
                    })
                }
                (Err(_), None) => Jobs::Failed,
                (Err(_), Some(wait)) => {
                    cx.background_executor().timer(wait).await;
                    continue;
                }
            };
            return own
                .update(cx, |pane, cx| {
                    // What came before is still good to see.
                    let keeps = matches!((&pane.jobs.1, &jobs), (Jobs::Known(_), Jobs::Failed));
                    if !keeps {
                        pane.show_jobs(jobs, cx);
                    }
                })
                .map_err(gone);
        }
    }

    fn show_jobs(&mut self, jobs: Jobs, cx: &mut Context<Self>) {
        self.jobs.1 = jobs;
        self.show(cx);
    }
}

/// As the chats show it.
fn part(of: &ForChat) -> Part {
    let (kind, label) = match of.kind {
        ForChatKind::Comment => ("comment", "Comment"),
        ForChatKind::Review => ("review", "Review"),
        ForChatKind::Check => ("check", "Check logs"),
    };
    Part {
        key: format!("{kind}:{}", of.id),
        title: of.title.clone(),
        label: label.into(),
        body: Body::Text(of.text.clone()),
    }
}

impl EventEmitter<Wanted> for RequestPane {}

impl Render for RequestPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.panel.clone()
    }
}
