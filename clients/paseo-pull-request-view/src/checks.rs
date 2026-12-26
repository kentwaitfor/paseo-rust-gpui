//! How the checks went: one line about all of them, and below it each one.

use std::f32::consts::PI;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, div, px, svg};
use paseo_pull_request::{Check, Group, Kind, PullRequest, Summary};
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, icon};

use crate::names;
use crate::panel::Panel;
use crate::parts::{Look, at_end};

/// Part of a ring that is drawn in a box of 20 by 20, clockwise.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Arc {
    kind: Kind,
    start: f32,
    length: f32,
}

const LINE: f32 = 3.;
const RADIUS: f32 = (20. - LINE) / 2.;
const AROUND: f32 = 2. * PI * RADIUS;
/// Between two arcs, which otherwise could not be told apart.
const GAP: f32 = 2.;
/// Also one check among many can be seen.
const LEAST: f32 = 1.5;

/// The share of each kind.
fn arcs(summary: &Summary) -> Vec<Arc> {
    let total = summary.total() as f32;
    let mut start = 0.;
    let arc = |group: &Group| {
        let share = group.checks.len() as f32 / total * AROUND;
        let arc = Arc {
            kind: group.kind,
            start,
            length: match summary.groups.len() {
                1 => AROUND,
                _ => (share - GAP).max(LEAST),
            },
        };
        start += share;
        arc
    };
    summary.groups.iter().map(arc).collect()
}

fn ring(summary: &Summary, look: &Look) -> Div {
    // Paseo turns it so that it begins at the top, but its web page and its desktop app don't.
    let turn = if cfg!(target_os = "ios") { -90 } else { 0 };
    let line = |dashes: String| {
        let file = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><circle cx="10" cy="10" r="{RADIUS}" fill="none" stroke="#000" stroke-width="{LINE}" transform="rotate({turn} 10 10)"{dashes}/></svg>"##
        );
        svg().data(file.as_bytes()).absolute().size_full()
    };
    let colors = &look.theme.colors;
    let arcs = arcs(summary).into_iter().map(|arc| {
        let Arc {
            kind,
            start,
            length,
        } = arc;
        let rest = AROUND - length;
        let dashes = format!(r#" stroke-dasharray="{length} {rest}" stroke-dashoffset="-{start}""#);
        line(dashes).text_color(match kind {
            Kind::Ignored => colors.foreground_extra_muted,
            _ => look.color(kind),
        })
    });
    div()
        .relative()
        .flex_none()
        .size(icon::LG)
        .child(line(String::new()).text_color(colors.surface3))
        .children(arcs)
}

/// A row for something that ran.
pub(crate) fn row(look: &Look) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .h(match look.sizing {
            Sizing::Pointer => px(32.),
            Sizing::Touch => px(36.),
        })
}

/// It says that it can be pressed.
pub(crate) fn hovered(
    theme: &Theme,
) -> impl Fn(gpui::StyleRefinement) -> gpui::StyleRefinement + use<> {
    let color = theme.colors.surface_sidebar_hover;
    move |row| row.bg(color)
}

impl Panel {
    pub(crate) fn draw_checks(
        &self,
        request: &PullRequest,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let summary = Summary::of(&request.checks);
        let (headline, detail) = (summary.outcome.headline(), summary.detail());
        let label = match detail.as_str() {
            "" => headline.into(),
            detail => format!("{headline}. {detail}"),
        };
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(look.base(headline).font_weight(FontWeight::MEDIUM))
            .children((!detail.is_empty()).then(|| look.small(detail)));
        let header = div()
            .named(names::CHECK_SUMMARY)
            .role(Role::Button)
            .aria_label(label)
            .aria_expanded(self.shows_checks)
            .flex()
            .items_center()
            .gap_2()
            .p_3()
            .hover(hovered(look.theme))
            .child(ring(&summary, look))
            .child(words)
            .child(look.arrow(self.shows_checks, icon::SM));
        let toggle = cx.listener(|panel, _, _, cx| panel.toggle_checks(cx));
        let groups = summary.groups.iter();
        let groups = groups.map(|group| self.draw_group(request, group, look, cx));
        let groups = (self.shows_checks && !summary.groups.is_empty())
            .then(|| div().pb_2().children(groups));
        div()
            .named(names::CHECKS)
            .flex_none()
            .child(
                Control::new(names::CHECK_SUMMARY, header, Ring::Missing)
                    .on_click(Box::new(toggle)),
            )
            .children(groups)
            .into_any_element()
    }

    fn draw_group(
        &self,
        request: &PullRequest,
        group: &Group,
        look: &Look,
        cx: &Context<Self>,
    ) -> Div {
        let kind = group.kind;
        let is_open = !self.folded_checks.contains(&kind);
        let name = names::group(kind);
        let header = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(group.label())
            .aria_expanded(is_open)
            .flex()
            .items_center()
            .gap_1()
            .px_3()
            .pt_2()
            .pb_1()
            .child(look.small(group.label()).font_weight(FontWeight::MEDIUM))
            .child(look.arrow(is_open, icon::XS));
        let toggle = cx.listener(move |panel, _, _, cx| {
            if !panel.folded_checks.remove(&kind) {
                panel.folded_checks.insert(kind);
            }
            cx.notify();
        });
        let rows = group.checks.iter().enumerate().filter(|_| is_open);
        div()
            .child(Control::new(name, header, Ring::Missing).on_click(Box::new(toggle)))
            .children(rows.map(|(at, check)| {
                let place = format!("{}-{at}", kind.id());
                self.draw_check(request, check, &place, look, cx)
            }))
    }

    fn draw_check(
        &self,
        request: &PullRequest,
        check: &Check,
        place: &str,
        look: &Look,
        cx: &Context<Self>,
    ) -> Control {
        let name = names::check(place);
        let add = (self.told.takes_chat && check.is_for_chat()).then(|| {
            let is_asked = self.asked.contains_key(&check.key());
            let label = if is_asked { "Adding..." } else { "Add to chat" };
            let add = (names::check_for_chat(place), label);
            let (id, wanted) = (request.number, check.clone());
            look.button(add, Icon::MessageSquarePlus, is_asked)
                .px(px(5.))
                .on_click(Box::new(cx.listener(move |panel, _, _, cx| {
                    cx.stop_propagation();
                    panel.add_check(id, &wanted, cx);
                })))
        });
        let timing = check.timing.clone();
        let row = row(look)
            .named(name.clone())
            .role(Role::Button)
            .aria_label(check.name.clone())
            .hover(hovered(look.theme))
            // The original's gets narrower with the texts.
            .child(look.kind_icon(check.kind, icon::SM).flex_shrink(1.))
            .child(look.base(check.name.clone()))
            .children(check.workflow.clone().map(|text| look.small(text)))
            .child(
                at_end()
                    .children(add)
                    .children(timing.map(|text| look.small(text))),
            );
        Control::new(name, row, Ring::Missing).on_click(self.opens(&check.url, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_shows_the_share_of_each_kind() {
        let some = Vec::<Check>::new();
        let group = |kind| Group {
            kind,
            checks: vec![],
        };
        assert!(arcs(&Summary::of(&some)).is_empty());
        // One kind alone has no gap.
        let mut summary = Summary::of(&some);
        summary.groups.push(group(Kind::Success));
        assert_eq!(arcs(&summary).len(), 1);
        assert_eq!(arcs(&summary)[0].length, AROUND);
    }
}
