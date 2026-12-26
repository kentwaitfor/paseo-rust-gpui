//! What is on each step.

use gpui::prelude::*;
use gpui::{App, Div, FontWeight, SharedString, Window, div, px};
use paseo_setup::Step;
use paseo_ui::card::{Room, line, row, row_with, rows};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::project_tile::{initial, project_tile};
use paseo_ui::switch::switch;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon};

use crate::names;

/// It stays the same in every theme.
const ADDED: Color = Color::hex(0x4ade80);

/// The title of a step and what it is about.
pub(crate) fn heading(step: Step, window: &Window, cx: &App) -> Div {
    let (title, description) = match step {
        Step::Appearance => ("Welcome to Paseo", "Let's start by picking a look"),
        Step::Providers => (
            "Your providers",
            "Paseo runs the agent CLIs already on this computer",
        ),
        Step::Projects => (
            "Add your projects",
            "Where do you want your agents to work on",
        ),
        Step::Orchestration => (
            "Let agents use Paseo",
            "Let your agents create workspaces and talk to other agents",
        ),
    };
    let theme = cx.theme();
    let (large, base) = (theme.font_sizes.xl, theme.font_sizes.base);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .named(names::TITLE)
                .text_size(large)
                .line_height(line(large, window))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.colors.foreground)
                .child(title),
        )
        .child(
            div()
                .named(names::DESCRIPTION)
                .text_size(base)
                .line_height(base * 1.5)
                .text_color(theme.colors.foreground_muted)
                .child(description),
        )
}

pub(crate) fn add_project(sizing: Sizing, window: &Window, cx: &App) -> Control {
    TextButton::new(names::ADD_PROJECT, "Add project", Look::Outlined)
        .icon(Icon::FolderPlus)
        .draw(sizing, window, cx)
}

/// The folders that the daemon has as projects.
pub(crate) fn added(roots: &[SharedString], sizing: Sizing, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let small = theme.font_sizes.sm;
    let rows_of = roots.iter().map(|root| {
        let name = last_part(root);
        // Below Paseo's smallest size.
        let tile = project_tile(root, initial(name).or(Some("?".into())), icon::MD)
            .text_size(px(10.))
            .line_height(line(px(10.), window))
            .font_weight(FontWeight::SEMIBOLD);
        let badge = div()
            .flex()
            .items_center()
            .gap_1()
            .text_size(small)
            .line_height(line(small, window))
            .text_color(theme.colors.foreground_muted)
            .child(Icon::Check.draw(px(14.), sizing).text_color(ADDED))
            .child("Added");
        let texts = (name.to_owned().into(), Some(root.clone()));
        let badge = (badge.into_any_element(), Room::Own);
        row_with(
            Some(tile.into_any_element()),
            texts,
            badge,
            sizing,
            theme,
            window,
        )
    });
    rows(rows_of, theme)
}

/// Without `turn` nobody can change it now.
pub(crate) fn tools(
    is_on: bool,
    turn: Option<Press>,
    sizing: Sizing,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let own = switch(
        names::TOOLS,
        "Enable tools",
        is_on,
        turn,
        sizing,
        window,
        cx,
    );
    let texts = (
        "Enable tools".into(),
        Some("Let Paseo and plugins give tools to agents.".into()),
    );
    let own = (own.into_any_element(), Room::Own);
    let theme = cx.theme();
    rows([row(texts, own, sizing, theme, window)], theme)
}

fn last_part(path: &str) -> &str {
    let mut parts = path.rsplit(['/', '\\']);
    parts.find(|part| !part.is_empty()).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_called_like_its_folder() {
        for (path, name) in [
            ("/work/shop", "shop"),
            ("/work/shop/", "shop"),
            (r"C:\work\shop", "shop"),
            ("shop", "shop"),
            ("/", "/"),
        ] {
            assert_eq!(last_part(path), name, "{path}");
        }
    }
}
