//! What is there in place of a pull request.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{Animation, AnimationExt, Context, Div, FontWeight, Role, Window, div, px, relative};
use paseo_ui::icon::Icon;
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, radius};
use paseo_ui::toolbar::{End, toolbar};

use crate::names;
use crate::panel::{Panel, PanelEvent};
use crate::parts::Look;

fn shape(theme: &Theme) -> Div {
    let shape = div().flex_none().rounded(radius::SM);
    shape.bg(theme.colors.surface_sidebar_selected)
}

/// They get stronger and weaker together.
fn pulsing(shapes: Div) -> impl IntoElement {
    shapes.with_animation(
        "pulse",
        Animation::new(Duration::from_secs(2)).repeat(),
        |shapes, part| {
            // There and back.
            let part = 1. - (part * 2. - 1.).abs();
            shapes.opacity(0.4 + 0.4 * part)
        },
    )
}

/// The shape of messages, until they are there.
pub(crate) fn activity(theme: &Theme) -> impl IntoElement {
    let row = |_| {
        let lines = div().flex_1().flex().flex_col().gap_1();
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(shape(theme).size(px(20.)).rounded(radius::FULL))
            .child(
                lines
                    .child(shape(theme).w(relative(0.7)).h(px(12.)))
                    .child(shape(theme).w(relative(0.45)).h(px(10.))),
            )
    };
    div()
        .named(names::ACTIVITY_LOADING)
        .role(Role::Label)
        .aria_label("Loading activity")
        .child(pulsing(
            div()
                .px_3()
                .flex()
                .flex_col()
                .gap_3()
                .children((0..3).map(row)),
        ))
}

impl Panel {
    pub(crate) fn draw_loading(look: &Look) -> impl IntoElement + use<> {
        let theme = look.theme;
        let header = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .child(shape(theme).w(relative(0.75)).h(px(16.)))
            .child(shape(theme).w(relative(0.4)).h(px(12.)));
        let button = || shape(theme).w(px(96.)).h(px(24.)).rounded(radius::LG);
        let check = |_| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .min_h(px(32.))
                .child(shape(theme).size(px(14.)).rounded(radius::FULL))
                .child(shape(theme).w(relative(0.6)).h(px(12.)))
        };
        let title = look.small("Checks").font_weight(FontWeight::MEDIUM);
        div()
            .named(names::LOADING)
            .role(Role::Label)
            .aria_label("Loading pull request")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.colors.surface_sidebar)
            .child(div().id("header").child(pulsing(header)))
            .child(
                toolbar(names::TOOLBAR, End::Icon, look.sizing, theme)
                    .px_3()
                    .child(pulsing(
                        div().flex().gap_2().child(button()).child(button()),
                    )),
            )
            .child(
                div()
                    .id("checks")
                    .py_2()
                    .child(title.px_3().py_2())
                    .child(pulsing(
                        div().flex().flex_col().gap_1().children((0..3).map(check)),
                    )),
            )
            .child(div().py_2().child(activity(theme)))
    }

    pub(crate) fn draw_failure(look: &Look, cx: &Context<Self>) -> impl IntoElement + use<> {
        let retry = cx.listener(|_, _, _, cx| cx.emit(PanelEvent::Refresh));
        let text = "Failed to refresh git state.";
        div()
            .named(names::FAILED)
            .role(Role::Label)
            .aria_label(text)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_4()
            .bg(look.theme.colors.surface_sidebar)
            .child(look.small(text))
            .child(
                look.button((names::RETRY, "Retry"), Icon::RotateCw, false)
                    .on_click(Box::new(retry)),
            )
    }

    pub(crate) fn draw_nothing(look: &Look, window: &Window) -> impl IntoElement + use<> {
        let (title, text) = (
            "No pull request yet",
            "Create a pull request for this checkout to see its details here.",
        );
        let size = window.rem_size() * 0.875;
        let muted = look.theme.colors.foreground_muted;
        div()
            .named(names::EMPTY)
            .role(Role::Label)
            .aria_label(title)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .p_6()
            .text_size(size)
            .text_color(look.theme.colors.foreground)
            .child(title)
            .child(div().text_color(muted).child(text))
    }
}
