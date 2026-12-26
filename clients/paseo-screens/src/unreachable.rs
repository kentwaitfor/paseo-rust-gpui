//! What there is in place of a workspace that is not known, while its daemon can't be reached.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, SharedString, Window, div, px};
use paseo_hosts::Refusal;
use paseo_ui::control::{Control, Details, Press, Ring};
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::names::Named;
use paseo_ui::shell::Asked;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::HostId;

use crate::away::{middle, muted, problem, sizing, texts};
use crate::screens::Screens;
use crate::{names, waiting};

/// How the connection to a daemon stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Reach {
    /// Also as long as it was never reached since the app started, as in Paseo.
    #[default]
    Connecting,
    Online,
    Offline,
    /// With what went wrong.
    Failed(String),
    /// The daemon doesn't take the app in.
    Refused(Refusal),
}

/// How wide the whole text of a problem can get.
const PROBLEM: gpui::Pixels = px(420.);

impl Screens {
    /// The open workspace is not known, and its daemon can't tell of it.
    pub(crate) fn is_cut_off(&self) -> bool {
        let Some(key) = self.selected.as_ref().filter(|_| self.page.is_none()) else {
            return false;
        };
        let reach = &self.hosts.told(&key.host).reach;
        self.workspace().is_none() && !matches!(reach, Reach::Connecting | Reach::Online)
    }

    /// `name` is what the user calls the daemon.
    pub(crate) fn draw_unreachable(
        host: &HostId,
        reach: &Reach,
        name: &str,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (title, status, why) = match reach {
            Reach::Connecting | Reach::Online => {
                return waiting::loading(names::WORKSPACE_LOADING, "Connecting", cx)
                    .into_any_element();
            }
            Reach::Refused(refusal) => return Self::draw_refused(host, refusal, window, cx),
            Reach::Offline => (format!("{name} is offline"), "Offline", None),
            Reach::Failed(why) => (format!("Cannot reach {name}"), "Error", Some(why)),
        };
        let texts = texts()
            .child(title)
            .child(muted(cx).child(format!("Host status: {status}")))
            .children(why.map(|why| cut_problem(why, window, cx)));
        middle(window, cx)
            .gap_3()
            .child(texts)
            .child(
                buttons()
                    .child(Self::retry_button(host, Some(Icon::RotateCw), window, cx))
                    .child(Self::manage_button(window, cx)),
            )
            .named(names::UNREACHABLE)
            .into_any_element()
    }

    pub(crate) fn draw_refused(
        host: &HostId,
        refusal: &Refusal,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (large, small) = (theme.font_sizes.lg, theme.font_sizes.sm);
        let line = |name, text: SharedString| {
            muted(cx)
                .text_size(small)
                .line_height((small * 1.4).round())
                .child(text)
                .named(name)
        };
        let said = [
            refusal
                .description
                .map(|text| line(names::REFUSED_WHY, text.into())),
            refusal
                .from_host
                .clone()
                .map(|text| line(names::REFUSED_BY, text.into())),
        ];
        let said = said.into_iter().flatten();
        let title = div()
            .text_size(large)
            .line_height(line_height(large, window))
            .font_weight(FontWeight::SEMIBOLD)
            .child(refusal.title.clone());
        let texts = texts().max_w(px(420.)).child(title).child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .children(said),
        );
        // There is no form for another password yet, but the user can add the host anew.
        let retry = (!refusal.wants_password).then(|| Self::retry_button(host, None, window, cx));
        middle(window, cx)
            .gap_4()
            .child(texts)
            .child(
                buttons()
                    .children(retry)
                    .child(Self::manage_button(window, cx)),
            )
            .named(names::REFUSED)
            .into_any_element()
    }

    pub(crate) fn retry_button(
        host: &HostId,
        icon: Option<Icon>,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let host = host.clone();
        let press: Press = Box::new(cx.listener(move |screens, _, _, _| {
            if let Some(daemon) = screens.hosts.daemon(&host) {
                daemon.reach_again();
            }
        }));
        let button = TextButton::new(names::REACH_AGAIN, "Retry", Look::Main);
        let button = icon.into_iter().fold(button, TextButton::icon);
        button.draw(sizing(window), window, cx).on_click(press)
    }

    pub(crate) fn manage_button(window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let press: Press = Box::new(cx.listener(|screens, _, _, cx| {
            // Without the shell there is nothing left to show them in.
            let _ = screens
                .shell
                .update(cx, |_, cx| cx.emit(Asked::DaemonSettings));
        }));
        TextButton::new(names::MANAGE_HOST, "Manage host", Look::Outlined)
            .icon(Icon::Settings)
            .draw(sizing(window), window, cx)
            .on_click(press)
    }
}

/// Three lines of it. A mouse that rests there shows all.
fn cut_problem(why: &str, window: &Window, cx: &gpui::App) -> impl IntoElement {
    let theme = cx.theme();
    let base = theme.font_sizes.base;
    let whole = div()
        .text_size(base)
        .line_height(line_height(base, window))
        .text_color(theme.colors.popover_foreground)
        .child(why.to_owned());
    let line = problem(why.to_owned(), cx).line_clamp(3).role(Role::Label);
    Control::new(names::AWAY_PROBLEM, line, Ring::Missing).details(Details {
        side: Side::Top,
        delay: Duration::ZERO,
        most: PROBLEM,
        content: whole.into_any_element(),
    })
}

pub(crate) fn buttons() -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap_2()
}
