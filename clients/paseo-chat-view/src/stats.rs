//! The button for the numbers that the provider told about a turn.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Div, Role, Stateful, Window, div, px};
use paseo_protocol::{AgentMetric, AgentMetricTone};
use paseo_ui::floating::Align;
use paseo_ui::font::line_height;
use paseo_ui::hover_card::{Around, HoverCard};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::metrics::{self, Metric, Tone};
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon};

use crate::names;

const TITLE: &str = "Turn stats";

/// What a provider reports, as the list of numbers shows it.
pub fn reported(metrics: &[AgentMetric]) -> Rc<[Metric]> {
    let metric = |metric: &AgentMetric| Metric {
        label: metric.label.clone().into(),
        value: metric.value.clone().into(),
        tone: match metric.tone {
            None | Some(AgentMetricTone::Default) => Tone::Plain,
            Some(AgentMetricTone::Ok) => Tone::Good,
            Some(AgentMetricTone::Warning) => Tone::Warning,
            Some(AgentMetricTone::Danger) => Tone::Danger,
        },
    };
    metrics.iter().map(metric).collect()
}

#[derive(IntoElement)]
pub(crate) struct StatsButton {
    name: Name,
    metrics: Rc<[Metric]>,
}

impl StatsButton {
    pub(crate) fn new(turn: &str, metrics: &[AgentMetric]) -> Self {
        Self {
            name: names::turn_stats(turn),
            metrics: reported(metrics),
        }
    }
}

impl RenderOnce for StatsButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Self { name, metrics } = self;
        let button = name.clone();
        HoverCard::new(
            name,
            names::TURN_STATS,
            TITLE,
            move |is_open, cx| draw(button, is_open, cx),
            move |around, window, cx| {
                let list = metrics::list(metrics.iter().cloned(), cx);
                match around {
                    Around::Sheet => list.into_any_element(),
                    Around::Card => in_card(list, window, cx).into_any_element(),
                }
            },
        )
        .align(Align::Start)
    }
}

fn draw(name: Name, is_open: bool, cx: &App) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    let active = colors.foreground;
    let color = if is_open {
        active
    } else {
        colors.foreground_muted
    };
    let group = name.as_str().to_owned();
    let drawing = Icon::ChartNoAxesColumn
        .draw(icon::SM, Sizing::Pointer)
        .text_color(color)
        .group_hover(group.clone(), move |style| style.text_color(active));
    div()
        .named(name)
        .group(group)
        .role(Role::Button)
        .aria_label(TITLE)
        .p_1()
        .child(drawing)
}

fn in_card(list: Div, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    let title = div()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground)
        .child(TITLE);
    div()
        .min_w(px(218.))
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .child(title)
        .child(list)
}
