//! The rows of trees of files and folders, which look the same everywhere.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Role, SharedString, Stateful, Window, div, px};

use crate::file_drag::FileSource;
use crate::file_icon::FileIcon;
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, Theme};

pub const ICON: Pixels = px(16.);
/// Above and below what is in a row.
pub const ABOVE: Pixels = px(6.);
/// Below the last row.
pub const END: Pixels = px(32.);
const INDENT: f32 = 16.;
const GUIDE: Pixels = px(1.);
const GUIDES: Name = Name::new("tree-indent-guide");

/// The name of the part of a row that is pressed.
pub fn pressed(row: &Name) -> Name {
    Name::of(row.as_str(), "toggle")
}

/// Where a row begins that is so many folders deep.
pub fn start(depth: usize) -> Pixels {
    px(12. + INDENT * depth as f32)
}

/// The lines of the folders above a row that is so many folders deep.
pub fn guides(depth: usize, theme: &Theme) -> impl Iterator<Item = Div> {
    let color = theme.colors.tree_guide;
    (0..depth).map(move |level| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(start(level) + (ICON - GUIDE) / 2.)
            .w(GUIDE)
            .bg(color)
            .debug_selector(|| GUIDES.as_str().to_owned())
    })
}

/// How high a row is.
pub fn height(window: &Window, theme: &Theme) -> Pixels {
    ABOVE + line_height(theme.font_sizes.base, window).max(ICON) + ABOVE
}

/// A row, without what is in it. The part of it that is pressed has a name of its own.
pub fn row(row: &Name, depth: usize, is_selected: bool, theme: &Theme) -> Stateful<Div> {
    let active = theme.colors.surface_sidebar_hover;
    div()
        .group(row.as_str().to_owned())
        .named(pressed(row))
        .role(Role::Button)
        .aria_selected(is_selected)
        .relative()
        .w_full()
        .flex()
        .items_center()
        .py(ABOVE)
        .pl(start(depth))
        .pr_2()
        .hover(move |row| row.bg(active))
        .active(move |row| row.bg(active))
        .when(is_selected, |row| row.bg(active))
        .children(guides(depth, theme))
}

/// The icon and the name at the start of the row that is called `row`.
pub fn title(
    row: &Name,
    name: impl Into<SharedString>,
    icon: impl IntoElement,
    window: &Window,
    theme: &Theme,
) -> Div {
    let size = theme.font_sizes.base;
    let text = div()
        .named(Name::of(row.as_str(), "name"))
        .min_w_0()
        .truncate()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground)
        .opacity(0.76)
        .group_hover(row.as_str().to_owned(), |text| text.opacity(1.))
        .child(name.into());
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2()
        .child(icon)
        .child(text)
}

/// Shows whether a folder is open.
pub fn chevron(is_open: bool, sizing: Sizing, theme: &Theme) -> impl IntoElement {
    let icon = if is_open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    icon.draw(ICON, sizing)
        .text_color(theme.colors.foreground_extra_muted)
}

/// Lets the mouse take a file at the title of its row. `more` is what the title has behind the name.
pub fn drag(
    source: &FileSource,
    row: &Name,
    title: Div,
    path: &str,
    more: impl Fn(&Window, &Theme) -> Option<Div> + Clone + 'static,
) -> Stateful<Div> {
    let name = path.rsplit('/').next().unwrap_or(path).to_owned();
    let ghost = move |window: &Window, cx: &App| {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let text = div()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(theme.colors.foreground)
            .child(name.clone());
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(FileIcon::new(&name, ICON))
            .child(text)
            .children(more(window, theme))
            .into_any_element()
    };
    source.drag((Name::of(row.as_str(), "drag"), title), path, ghost)
}
