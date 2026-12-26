//! The line below the title of a workspace: what it has besides its name.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, MouseButton, Role, SharedString, Stateful, Window, div, px};
use paseo_content::diff::compact;
use paseo_ui::color::Color;
use paseo_ui::control::Press;
use paseo_ui::font::lines as lines_of;
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, Theme, icon};
use paseo_ui::tight::tight;
use paseo_workspaces::{
    ChangeRequest, ChangeState, Checks, Detail, Elsewhere, Row, Service, Workspace,
};

use crate::labels::chips;
use crate::mark;
use crate::names;
use crate::sizes::{LINE, Sizes};
use crate::view::Look;

/// `None` if there is nothing. `open_change` opens the page of the pull request.
pub(crate) fn meta(row: &Row, look: &Look, open_change: Press, cx: &App) -> Option<Div> {
    let theme = cx.theme();
    let (sizes, badges) = (look.sizes, &look.badges);
    let mut details = look.shown.details(row);
    details.retain(|own| !matches!(own, Detail::Service(_)) || !sizes.is_compact);
    let host = &row.workspace.key.host;
    let badge = badges.get(host).map(|badge| {
        let badge = badge.clone().draw(theme);
        badge.named(names::host_badge(host)).into_any_element()
    });
    // Where it is comes before what goes on there.
    let is_place = |own: &&Detail<'_>| matches!(own, Detail::Branch(_) | Detail::Project(_));
    let places = details.iter().take_while(is_place).count();
    let has_badge = badge.is_some();
    if details.is_empty() && !has_badge {
        return None;
    }
    let mut open_change = Some(open_change);
    let details = details.into_iter().enumerate();
    let details = details.filter_map(|(place, own)| {
        Some(match own {
            Detail::Branch(name) => {
                identity(names::BRANCH, Icon::GitBranch, name, sizes, theme).into_any_element()
            }
            Detail::Project(name) => {
                identity(names::PROJECT, Icon::Folder, name, sizes, theme).into_any_element()
            }
            // There is only one.
            Detail::Change(own) => {
                change(own, open_change.take()?, sizes, theme).into_any_element()
            }
            Detail::Checks {
                checks: own,
                has_text,
            } => checks(own, has_text, sizes, theme).into_any_element(),
            Detail::Service(own) => service(own, sizes, theme).into_any_element(),
            Detail::Labels(own) => {
                chips(own, place == 0 && !has_badge, sizes, theme).into_any_element()
            }
        })
    });
    let mut details: Vec<_> = details.collect();
    details.splice(places..places, badge);
    let line = div()
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .text_size(theme.font_sizes.sm)
        .line_height(sizes.line())
        .children(details);
    Some(line)
}

/// Where a subagent works, after the `badge` of its host if that is another one. On a phone, the pull request takes the place of the changed lines.
pub(crate) fn elsewhere(
    own: &Elsewhere,
    badge: Option<AnyElement>,
    open_change: Press,
    sizes: Sizes,
    window: &Window,
    theme: &Theme,
) -> Div {
    let (change, is_touch) = (own.change.as_ref(), sizes.is_touch());
    let checks = change.and_then(|change| change.checks);
    let lines = own.lines.filter(|_| !is_touch || change.is_none());
    let place = own.place.clone().map(|place| {
        let muted = theme.colors.foreground_muted;
        div()
            .named(names::PLACE)
            .flex()
            .items_center()
            .gap(px(3.))
            .min_w_0()
            .text_color(muted)
            .child(Icon::Folder.draw(icon::XS, sizes.sizing).text_color(muted))
            .child(div().flex().min_w_0().child(tight(place).shortens()))
    });
    let signals = &theme.colors.signals;
    let count = |sign: char, count, color| {
        div()
            .text_color(color)
            .child(tight(format!("{sign}{}", compact(count))))
    };
    let lines = lines.map(|(added, deleted)| {
        div()
            .named(names::LINES)
            .flex_none()
            .h(LINE)
            .flex()
            .items_center()
            .gap_1()
            .line_height(lines_of(window).1)
            .child(count('+', added, signals.status_success))
            .child(count('-', deleted, signals.status_danger))
    });
    div()
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .text_size(theme.font_sizes.sm)
        .line_height(sizes.line())
        .children(badge)
        .children(place)
        .children(change.map(|change| self::change(change, open_change, sizes, theme)))
        .children(checks.map(|checks| self::checks(checks, !is_touch, sizes, theme)))
        .children(lines)
}

/// A phone has no room for it.
pub(crate) fn shown_service(own: &Workspace, sizes: Sizes) -> Option<&Service> {
    own.service.as_ref().filter(|_| !sizes.is_compact)
}

pub(crate) fn service_label(service: &Service) -> String {
    let how = if service.is_healthy {
        "running"
    } else {
        "unhealthy"
    };
    format!("Service {} {how}", service.name)
}

fn item() -> Div {
    div().flex().items_center().gap(px(3.)).flex_none()
}

pub(crate) fn change_icon(state: ChangeState, theme: &Theme) -> (Icon, Color) {
    let signals = &theme.colors.signals;
    match state {
        ChangeState::Open => (Icon::GitPullRequest, signals.status_success),
        ChangeState::Merged => (Icon::GitMerge, signals.status_merged),
        ChangeState::Closed => (Icon::GitPullRequestClosed, signals.status_danger),
    }
}

/// The only one to press. The mouse makes its icon say that it leads out of the app.
fn change(change: &ChangeRequest, open: Press, sizes: Sizes, theme: &Theme) -> Stateful<Div> {
    let (drawing, color) = change_icon(change.state, theme);
    let word = match change.state {
        ChangeState::Open => "",
        ChangeState::Merged => " Merged",
        ChangeState::Closed => " Closed",
    };
    let foreground = theme.colors.foreground;
    let group = SharedString::from("change-request");
    let icons = div()
        .relative()
        .size(icon::XS)
        .flex_none()
        .child(
            div()
                .group_hover(group.clone(), |icon| icon.opacity(0.))
                .child(drawing.draw(icon::XS, sizes.sizing).text_color(color)),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .opacity(0.)
                .group_hover(group.clone(), |icon| icon.opacity(1.))
                .child(
                    Icon::ExternalLink
                        .draw(icon::XS, sizes.sizing)
                        .text_color(foreground),
                ),
        );
    item()
        .group(group)
        .named(names::CHANGE_REQUEST)
        .role(Role::Link)
        .aria_label(change.label())
        .text_color(theme.colors.foreground_muted)
        .hover(move |item| item.text_color(foreground))
        .active(|item| item.opacity(0.82))
        // The row around it would open the workspace.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            open(event, window, cx);
        })
        .child(icons)
        .child(format!("{}{word}", change.number))
}

fn checks(checks: Checks, has_word: bool, sizes: Sizes, theme: &Theme) -> Stateful<Div> {
    let (size, sizing) = (icon::XS, sizes.sizing);
    let (drawing, color, word) = match checks {
        Checks::Passed => (
            mark::passed(size, sizing),
            theme.colors.signals.status_success,
            "passed",
        ),
        Checks::Failed => (
            mark::failed(size, sizing),
            theme.colors.signals.status_danger,
            "failed",
        ),
        Checks::Running { .. } => (
            mark::pie(checks.quarters(), size, sizing),
            theme.colors.signals.status_warning,
            "running",
        ),
    };
    item()
        .named(names::checks(word))
        .aria_label(format!("Checks {word}"))
        .text_color(color)
        .child(drawing.text_color(color))
        .children(has_word.then_some(word))
}

/// The name of its branch or project. It gets shorter if there is no room.
fn identity(name: Name, drawing: Icon, text: &str, sizes: Sizes, theme: &Theme) -> Stateful<Div> {
    let muted = theme.colors.foreground_muted;
    div()
        .named(name)
        .flex()
        .items_center()
        .gap(px(3.))
        .min_w_0()
        .text_color(muted)
        .child(drawing.draw(icon::XS, sizes.sizing).text_color(muted))
        .child(div().min_w_0().truncate().child(text.to_owned()))
}

/// Its name can be long, so it is what gets shorter if there is no room.
fn service(service: &Service, sizes: Sizes, theme: &Theme) -> Stateful<Div> {
    let (name, color) = if service.is_healthy {
        (names::SERVICE, theme.colors.signals.status_success)
    } else {
        (names::UNHEALTHY_SERVICE, theme.colors.signals.status_danger)
    };
    div()
        .flex()
        .items_center()
        .gap(px(3.))
        .min_w_0()
        .named(name)
        .aria_label(service_label(service))
        .text_color(color)
        .child(Icon::Globe.draw(icon::XS, sizes.sizing).text_color(color))
        .child(div().min_w_0().truncate().child(service.name.clone()))
}

/// A number with its icon, beside the title.
pub(crate) fn count(
    drawing: gpui::Svg,
    count: i64,
    color: Color,
    sizes: Sizes,
    theme: &Theme,
) -> Div {
    item()
        // In the middle of the line of the title.
        .mt((sizes.title_line() - sizes.line()) / 2.)
        .text_size(theme.font_sizes.sm)
        .line_height(sizes.line())
        .text_color(color)
        .child(drawing.text_color(color))
        .child(count.to_string())
}
