//! The picture that stands for a workspace outside of the list.

use gpui::prelude::*;
use gpui::{Div, Pixels, SharedString, div, px};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::theme::Theme;
use paseo_workspaces::{Dock, ProjectKey, State};

use crate::mark::{self, Backdrop};

const SIZE: Pixels = px(16.);

/// What there is to see on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// `None` for a workspace that belongs to no project.
    pub project: Option<(ProjectKey, SharedString)>,
    /// Not for one in the archive, where nothing runs.
    pub state: Option<State>,
}

impl Picture {
    /// `row` is the name of the group of the row, if the row changes its color under a mouse.
    pub fn draw(&self, row: Option<SharedString>, is_selected: bool, theme: &Theme) -> Div {
        let row = row.unwrap_or_else(|| "nothing".into());
        let backdrop = Backdrop::of_tab(row, Dock::Main, is_selected, false);
        let badge = |state| mark::small_badge(state, &backdrop, theme);
        let picture = match &self.project {
            Some((key, name)) => mark::tile(key, name, SIZE)
                .text_size(px(9.))
                .line_height(px(11.))
                .into_any_element(),
            None => Icon::NoProject
                .draw(SIZE, Sizing::Pointer)
                .text_color(theme.colors.foreground_muted)
                .into_any_element(),
        };
        div()
            .relative()
            .size(SIZE)
            .flex_none()
            .child(picture)
            .children(self.state.and_then(badge))
    }
}
