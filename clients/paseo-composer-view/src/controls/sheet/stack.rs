//! The page with the models. The providers are cards below each other, and the open one has a list
//! that scrolls by itself. One that is alone, and what a search finds, fills the page.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, ListSizingBehavior, Pixels, Role, Stateful, Window, canvas, div,
    percentage, px, uniform_list,
};
use paseo_composer::models::{Active, Item, Models, Pane, Railed};
use paseo_ui::card;
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon};

use super::super::models::{
    draw_fold, draw_model, loading, nothing, nothing_found, retry_button, sign,
};
use super::Sheet;
use crate::names;
use crate::sizes::is_compact;

/// The height of the list of the open provider, whatever is in it. So what is below stays there.
pub(super) const OPEN: Pixels = px(220.);
const HEADER: Pixels = px(44.);

/// How a list fits into the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    Fixed,
    /// As high as its rows, but not higher than the page.
    Page,
}

impl Sheet {
    pub(super) fn draw_models(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let stack = &self.stack;
        let theme = cx.theme();
        match &stack.pane {
            _ if stack.providers.is_empty() => {
                let sign = sign(Icon::TriangleAlert, icon::MD, theme);
                let why = "No available providers on the selected host";
                let content = nothing(why.into(), sign, window, cx);
                content.named(names::NO_PROVIDERS).into_any_element()
            }
            Some(Pane::NothingFound(search)) => {
                nothing_found(search, window, cx).into_any_element()
            }
            Some(Pane::Found(_)) => {
                let list = self.draw_list(Fit::Page, cx);
                fill(None, list, cx).named(names::FOUND).into_any_element()
            }
            Some(pane) if stack.is_alone() => {
                let header = draw_header(&stack.providers[0], true, window, cx);
                let content = self.draw_content(pane, Fit::Page, window, cx);
                let page = fill(Some(header.into_any_element()), content, cx);
                page.named(names::STACK).into_any_element()
            }
            _ => self.draw_stack(window, cx).into_any_element(),
        }
    }

    fn draw_stack(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let cards = self.stack.providers.iter().enumerate().map(|(at, railed)| {
            let is_open = self.stack.open == Some(at);
            let pane = self.stack.pane.as_ref().filter(|_| is_open);
            let content = pane.map(|pane| {
                let content = self.draw_content(pane, Fit::Fixed, window, cx);
                let line = cx.theme().colors.border;
                div().border_t_1().border_color(line).child(content)
            });
            let card = card::card(cx.theme()).overflow_hidden();
            card.child(self.draw_fold_header(railed, is_open, window, cx))
                .children(content)
        });
        let cards: Vec<_> = cards.collect();
        let content = div().px_4().pt_2().pb_4().flex().flex_col().gap_2();
        self.scrolling(names::STACK, content.children(cards))
    }

    /// Opens and closes the list of a provider.
    fn draw_fold_header(
        &self,
        railed: &Railed,
        is_open: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> Control {
        let theme = cx.theme();
        let state = match railed.state {
            _ if is_open => None,
            Models::Ready(_) => None,
            Models::Loading => {
                let name = Name::of(names::provider(&railed.id).as_str(), "spinner");
                let color = theme.colors.foreground_muted;
                let spinner = spinner(name, SpinnerSize::Tiniest, color);
                Some(spinner.into_any_element())
            }
            Models::Failed(_) => {
                Some(sign(Icon::TriangleAlert, icon::SM, theme).into_any_element())
            }
        };
        let turned = percentage(if is_open { 0.5 } else { 0. });
        let arrow = sign(Icon::ChevronDown, icon::SM, theme);
        let arrow = arrow.with_transformation(gpui::Transformation::rotate(turned));
        let name = match is_open {
            true => names::open_provider(&railed.id),
            false => names::provider(&railed.id),
        };
        let provider = railed.id.clone();
        let press = cx.listener(move |own, _, _, cx| {
            own.models.toggle(&provider);
            own.changed(cx);
        });
        let pressed = theme.colors.surface2;
        let header = draw_header(railed, false, window, cx)
            .named(name.clone())
            .role(Role::Button)
            .aria_label(railed.label.clone())
            .aria_expanded(is_open)
            .active(move |header| header.bg(pressed))
            .children(state)
            .child(div().flex_none().mr(px(-4.)).child(arrow));
        let header = Control::new(name, header, Ring::Inside(px(0.)));
        card::round(header, (true, !is_open)).on_click(Box::new(press))
    }

    /// What there is below the header of a provider.
    fn draw_content(
        &self,
        pane: &Pane,
        fit: Fit,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let centered = |content: Div| {
            let place = div().flex().flex_col().items_center().justify_center();
            let place = match fit {
                Fit::Fixed => place.h(OPEN),
                Fit::Page => place.min_h(OPEN),
            };
            place.child(content).into_any_element()
        };
        match pane {
            Pane::Models(..) | Pane::Found(_) | Pane::NothingFound(_) => self.draw_list(fit, cx),
            Pane::Loading(_) => centered(loading(window, cx)),
            Pane::Failed { provider, why, .. } => {
                let mark = sign(Icon::TriangleAlert, icon::MD, cx.theme());
                let provider = provider.clone();
                let retry = cx.listener(move |own, _, _, cx| {
                    let row = &own.row;
                    let ask = row.update(cx, |row, cx| row.retry_provider(&provider, cx));
                    own.is_retrying = ask.is_ok();
                    cx.notify();
                });
                let retry = retry_button(self.is_retrying, Box::new(retry), window, cx);
                centered(nothing(why.clone().into(), mark, window, cx).child(retry))
            }
        }
    }

    fn draw_list(&self, fit: Fit, cx: &Context<Self>) -> AnyElement {
        let count = self.stack.items().len();
        let rows = cx.processor(|own, range, window, cx| own.draw_rows(range, window, cx));
        let id = names::STACK_ROWS.as_str().to_owned();
        let list = uniform_list(id, count, rows)
            .w_full()
            .pb_1()
            .track_scroll(&self.rows);
        if fit == Fit::Page {
            let list = list.with_sizing_behavior(ListSizingBehavior::Infer);
            return list.min_h_0().flex_shrink(1.).into_any_element();
        }
        let place = self.place.clone();
        let place = canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| {});
        let frame = div().named(names::STACK_ROWS).relative().h(OPEN);
        frame
            .child(place.absolute().size_full())
            .child(list.h(OPEN))
            .into_any_element()
    }

    fn draw_rows(
        &self,
        range: Range<usize>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = cx.theme();
        let is_search = self.stack.is_search();
        let items = self.stack.items().get(range.clone());
        let rows = items.into_iter().flatten().zip(range).map(|(item, at)| {
            let line = match item {
                Item::Model { row, fold } => {
                    let is_chosen = self.controls.models.is_chosen(row);
                    draw_model(row, *fold, is_search, is_chosen, theme)
                }
                Item::Fold {
                    provider,
                    why,
                    count,
                    is_open,
                } => draw_fold(provider, *why, *count, *is_open, theme),
            };
            let is_active = self.stack.active == Some(at);
            let row = line.draw(is_active, theme.colors.surface_selected, window, cx);
            let row = row.when(is_compact(window), Styled::px_4);
            let (key, was_open) = (item.key(), matches!(item, Item::Fold { is_open: true, .. }));
            let press = cx.listener(move |own, _, window, cx| match &key {
                Active::Model { provider, model } => own.pick(provider, model, window, cx),
                Active::Fold(provider) => {
                    own.models.toggle_fold(provider, was_open);
                    own.changed(cx);
                }
            });
            let is_first = is_search && at == 0;
            let row = card::round(row, (is_first, false));
            row.on_click(press).into_any_element()
        });
        rows.collect()
    }
}

/// The icon and the name of a provider. The name is known by itself if nothing can be pressed.
fn draw_header(railed: &Railed, is_alone: bool, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    let mark = sign(Icon::of_provider(&railed.id), icon::SM, theme);
    let label = div()
        .truncate()
        .text_size(size)
        .line_height(card::line(size, window))
        .text_color(theme.colors.foreground)
        .child(railed.label.clone());
    let label = match is_alone {
        true => label
            .named(names::open_provider(&railed.id))
            .into_any_element(),
        false => label.into_any_element(),
    };
    div()
        .flex_none()
        .h(HEADER)
        .px_3()
        .when(is_compact(window), Styled::px_4)
        .flex()
        .items_center()
        .gap_2()
        .child(div().flex_none().w_4().flex().justify_center().child(mark))
        .child(div().flex_1().min_w_0().child(label))
}

/// A card that grows with its list up to the end of the page.
fn fill(header: Option<AnyElement>, list: AnyElement, cx: &App) -> Div {
    let theme = cx.theme();
    let has_header = header.is_some();
    let body = div()
        .flex_shrink(1.)
        .min_h_0()
        .flex()
        .flex_col()
        .when(has_header, |body| {
            body.border_t_1().border_color(theme.colors.border)
        })
        .child(list);
    let card = card::card(theme)
        .flex_shrink(1.)
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden();
    div()
        .flex_1()
        .min_h_0()
        .px_4()
        .py_2()
        .flex()
        .flex_col()
        .child(card.children(header).child(body))
}
