//! What there is in place of a workspace that is not known, while its daemon can't be reached.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, px,
};
use paseo_hosts::Refusal;
use paseo_ui::alert::{Alert, Kind, Size};
use paseo_ui::control::{Control, Details, Press, Ring};
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::shell::{AboutRefusal, Asked, RefusalWanted};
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

const ENTER_PASSWORD: &str = "Enter password";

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
        let large = cx.theme().font_sizes.lg;
        let said = said_of(refusal, (names::REFUSED_WHY, names::REFUSED_BY), cx);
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
        let button = match refusal.wants_password {
            true => TextButton::new(names::REACH_AGAIN, ENTER_PASSWORD, Look::Main)
                .draw(sizing(window), window, cx)
                .on_click(Self::show_refusal(host, cx))
                .into_any_element(),
            false => Self::retry_button(host, None, window, cx).into_any_element(),
        };
        middle(window, cx)
            .gap_4()
            .child(texts)
            .child(
                buttons()
                    .child(button)
                    .child(Self::manage_button(window, cx)),
            )
            .named(names::REFUSED)
            .into_any_element()
    }

    /// What there is in the tab of an agent that is not known, while its daemon refuses the app.
    pub(crate) fn draw_refused_agent(
        host: &HostId,
        refusal: &Refusal,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let names = (names::AGENT_REFUSED_WHY, names::AGENT_REFUSED_BY);
        let said = said_of(refusal, names, cx).map(|line| line.line_clamp(3));
        let said = div().flex().flex_col().gap_1().children(said);
        let (label, press) = match refusal.wants_password {
            true => (ENTER_PASSWORD, Self::show_refusal(host, cx)),
            false => ("Retry", Self::reach_again(host, cx)),
        };
        let button = TextButton::new(names::AGENT_REACH_AGAIN, label, Look::Main)
            .small()
            .draw(sizing(window), window, cx)
            .on_click(press);
        let kind = (Kind::Error, Size::Small);
        let alert = Alert::new(names::AGENT_REFUSED, kind, refusal.title.clone(), "")
            .body(said.into_any_element())
            .actions(vec![button.into_any_element()])
            .draw(window, cx);
        middle(window, cx)
            .child(alert.max_w_full())
            .into_any_element()
    }

    /// Opens the sheet in which another password can be given.
    fn show_refusal(host: &HostId, cx: &Context<Self>) -> Press {
        let host = host.clone();
        Box::new(cx.listener(move |screens, _, _, cx| screens.want_refusal(&host, cx)))
    }

    pub(crate) fn want_refusal(&self, host: &HostId, cx: &mut Context<Self>) {
        let wanted = RefusalWanted {
            host: host.0.clone(),
            wish: AboutRefusal::Show,
        };
        // Without the shell there is nothing left to show it in.
        let _ = self.shell.update(cx, |_, cx| cx.emit(wanted));
    }

    fn reach_again(host: &HostId, cx: &Context<Self>) -> Press {
        let host = host.clone();
        Box::new(cx.listener(move |screens, _, _, _| {
            if let Some(daemon) = screens.hosts.daemon(&host) {
                daemon.reach_again();
            }
        }))
    }

    pub(crate) fn retry_button(
        host: &HostId,
        icon: Option<Icon>,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let press = Self::reach_again(host, cx);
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

/// What the app and the daemon say of a refusal, each on lines of its own.
fn said_of(
    refusal: &Refusal,
    (why, by): (Name, Name),
    cx: &App,
) -> impl Iterator<Item = Stateful<Div>> + use<> {
    let small = cx.theme().font_sizes.sm;
    let line = |name, text: SharedString| {
        muted(cx)
            .text_size(small)
            .line_height((small * 1.4).round())
            .child(text)
            .named(name)
    };
    let own = refusal.description.map(|text| line(why, text.into()));
    let from_host = refusal.from_host.clone();
    let from_host = from_host.map(|text| line(by, text.into()));
    own.into_iter().chain(from_host)
}

/// Three lines of it. A mouse that rests there shows all.
fn cut_problem(why: &str, window: &Window, cx: &App) -> impl IntoElement {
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
