//! How the app looks.

use gpui::prelude::*;
use gpui::{App, Div, Entity, Window, div};
use paseo_ui::control::Press;
use paseo_ui::theme::{ActiveTheme, prefer};

use crate::choices::{Choices, preference};
use crate::parts::{card, section};
use crate::theme_tile::themes;

pub(crate) fn appearance(
    choices: &Entity<Choices>,
    is_compact: bool,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let chosen = choices.read(cx).settings().theme;
    let choose = |choice| -> Press {
        let choices = choices.clone();
        Box::new(move |_, window, cx| {
            choices.update(cx, |choices, cx| {
                choices.change(|settings| settings.theme = choice, cx);
            });
            prefer(preference(choice), window, cx);
        })
    };
    let themes = themes(chosen, is_compact, choose, theme, window);
    div().child(section(
        "Theme",
        card(theme).p_3().child(themes),
        theme,
        window,
    ))
}
