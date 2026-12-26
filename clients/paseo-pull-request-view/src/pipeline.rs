//! The jobs of GitLab, in place of the checks.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, div, px};
use paseo_protocol::{
    CheckoutCheckDetailsPipelineStagesItem as Stage,
    CheckoutCheckDetailsPipelineStagesItemJobsItem as Job,
};
use paseo_pull_request::{Pipeline, count, duration, job, stage};
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::icon;

use crate::checks::{hovered, row};
use crate::names;
use crate::panel::{Jobs, Panel};
use crate::parts::{Look, at_end};

impl Panel {
    pub(crate) fn draw_pipeline(
        &self,
        pipeline: &Pipeline,
        jobs: &Jobs,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let stages = match jobs {
            Jobs::Known(stages) => stages.as_slice(),
            _ => &[],
        };
        let counts = count(
            stages
                .iter()
                .flat_map(|stage| stage.jobs.iter().flatten())
                .map(job),
        );
        let mut summary: Vec<_> = counts
            .into_iter()
            .map(|(kind, count)| {
                let count = look.count(look.kind_icon(kind, icon::XS), count, look.color(kind));
                div().child(count.named(names::job_count(kind)))
            })
            .collect();
        if summary.is_empty() {
            summary.push(div().child(look.kind_icon(pipeline.kind(), icon::SM)));
        }
        let toggle = cx.listener(|panel, _, _, cx| panel.toggle_checks(cx));
        let header = look
            .section((names::JOBS, "Pipeline"), self.shows_checks, summary)
            .on_click(Box::new(toggle));
        let says = |text| look.says(names::JOBS_SAY, text).into_any_element();
        let body = self.shows_checks.then(|| {
            let content = match jobs {
                Jobs::Nothing => vec![],
                Jobs::Loading => vec![says("Loading pipeline…")],
                Jobs::Failed => vec![says("Could not load pipeline jobs")],
                Jobs::Known(stages) if stages.is_empty() => vec![says("No jobs")],
                Jobs::Known(stages) => {
                    let stages = stages.iter().enumerate();
                    let stages = stages.map(|(at, stage)| self.draw_stage(at, stage, look, cx));
                    stages.map(IntoElement::into_any_element).collect()
                }
            };
            div()
                .pb_3()
                .child(self.draw_run(pipeline, look, cx))
                .children(content)
        });
        div()
            .flex_none()
            .child(header)
            .children(body)
            .into_any_element()
    }

    fn draw_run(&self, pipeline: &Pipeline, look: &Look, cx: &Context<Self>) -> AnyElement {
        let title = format!("Pipeline #{}", pipeline.id);
        let status = Some(&pipeline.status).filter(|status| !status.is_empty());
        let line = row(look)
            .child(look.kind_icon(pipeline.kind(), icon::SM))
            .child(look.base(title.clone()))
            .children(status.map(|status| look.small(status.clone())))
            .children(
                pipeline
                    .url
                    .is_some()
                    .then(|| at_end().child(look.muted_icon(Icon::ExternalLink, icon::XS))),
            );
        self.link(
            names::PIPELINE,
            title,
            line,
            pipeline.url.as_ref(),
            look,
            cx,
        )
    }

    /// A row that leads to `url`, if there is one.
    fn link(
        &self,
        name: Name,
        label: String,
        row: Div,
        url: Option<&String>,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let row = row.named(name.clone()).role(Role::Button).aria_label(label);
        let row = row.hover(hovered(look.theme));
        match url {
            Some(url) => Control::new(name, row, Ring::Missing)
                .on_click(self.opens(url, cx))
                .into_any_element(),
            None => row.into_any_element(),
        }
    }

    fn draw_stage(&self, at: usize, told: &Stage, look: &Look, cx: &Context<Self>) -> Div {
        let jobs = told.jobs.iter().flatten().enumerate();
        div()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .child(look.kind_icon(stage(&told.status), icon::SM))
                    .child(spaced(&told.name.to_uppercase(), look)),
            )
            .children(jobs.map(|(number, job)| {
                self.draw_job(names::job(format!("{at}-{number}")), job, look, cx)
            }))
    }

    fn draw_job(&self, name: Name, told: &Job, look: &Look, cx: &Context<Self>) -> AnyElement {
        let may_fail = told.allow_failure == Some(true);
        let line = div()
            .flex()
            .items_center()
            .gap_2()
            .py_2()
            .pr_3()
            .pl_6()
            .min_h(px(32.))
            .child(look.kind_icon(job(told), icon::SM))
            .child(look.base(told.name.clone()))
            .children(may_fail.then(|| look.small("allowed to fail")))
            .child(at_end().children(duration(told).map(|text| look.small(text))));
        let url = told.url.as_ref().and_then(Option::as_ref);
        let url = url.filter(|url| !url.is_empty());
        self.link(name, told.name.clone(), line, url, look, cx)
    }
}

/// With a little more room after each letter, which GPUI has no setting for.
fn spaced(text: &str, look: &Look) -> Div {
    let letter = |letter: char| look.small(letter.to_string()).flex_none().pr(px(0.5));
    div()
        .min_w_0()
        .flex()
        .overflow_hidden()
        .font_weight(FontWeight::MEDIUM)
        .children(text.chars().map(letter))
}
