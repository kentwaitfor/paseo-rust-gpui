//! What is shown in place of a file.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Div, FontWeight, Role, SharedString, Stateful, Window, div, px,
};
use paseo_files::size_text;
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_ui::tight::tight;

use crate::names;

pub type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

fn centered() -> Div {
    div()
        .size_full()
        .p_4()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
}

fn says(
    name: Name,
    text: impl Into<SharedString>,
    window: &Window,
    theme: &Theme,
) -> Stateful<Div> {
    let (text, size) = (text.into(), theme.font_sizes.base);
    div()
        .named(name)
        .role(Role::Label)
        .aria_label(text.clone())
        .text_center()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground_muted)
        .child(text)
}

pub fn loading(window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let color = theme.colors.foreground_muted;
    centered()
        .child(spinner(names::FILE_LOADING, SpinnerSize::Small, color))
        .child(says(names::FILE_MESSAGE, "Loading file...", window, theme).mt_2())
        .into_any_element()
}

pub fn problem(problem: &str, retry: Option<Press>, window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let problem = says(names::FILE_MESSAGE, problem.to_owned(), window, theme)
        .text_color(theme.colors.destructive);
    let retry =
        retry.map(|press| button((names::FILE_RETRY, "Retry"), None, window, cx).on_click(press));
    centered().child(problem).children(retry).into_any_element()
}

/// For a file that no view can show.
pub fn no_view(size: u64, download: Press, window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let named = (names::FILE_DOWNLOAD, "Download");
    centered()
        .child(says(
            names::FILE_MESSAGE,
            "Binary preview unavailable",
            window,
            theme,
        ))
        .child(says(names::FILE_SIZE, size_text(size), window, theme))
        .child(button(named, Some(Icon::Download), window, cx).on_click(download))
        .into_any_element()
}

pub fn too_large(size: u64, window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    centered()
        .named(names::FILE_TOO_LARGE)
        .child(says(
            names::FILE_MESSAGE,
            "This file is too large to display",
            window,
            theme,
        ))
        .child(says(names::FILE_SIZE, size_text(size), window, theme))
        .into_any_element()
}

/// Says that the disk has something else. `answers` are for overwriting it and for reading it again. Without them the
/// file is gone.
pub fn conflict(answers: Option<[Option<Press>; 2]>, window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (title, about) = match &answers {
        None => ("File deleted on disk", Some("The open copy is preserved.")),
        Some([Some(_), _]) => (
            "Changed on disk",
            Some("The local buffer was preserved. Choose which version to keep."),
        ),
        Some([None, _]) => ("Changed on disk", None),
    };
    let sizes = theme.font_sizes;
    let line = |text: &'static str, size, color: Color| {
        div()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(color)
            .child(text)
    };
    let buttons = answers.map(|answers| {
        let names = [
            (names::FILE_OVERWRITE, "Overwrite"),
            (names::FILE_RELOAD, "Reload"),
        ];
        let buttons = names
            .into_iter()
            .zip(answers)
            .filter_map(|(named, press)| Some(button(named, None, window, cx).on_click(press?)));
        div().flex_none().ml_auto().flex().gap_2().children(buttons)
    });
    div()
        .named(names::FILE_CONFLICT)
        .role(Role::Alert)
        .aria_label(title)
        .flex_none()
        .min_h(px(48.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(WARNING)
        .bg(theme.colors.surface1)
        .child(
            Icon::TriangleAlert
                .draw(icon::SM, Sizing::Pointer)
                .text_color(WARNING),
        )
        .child(
            div()
                .flex_1()
                .flex_basis(px(180.))
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(line(title, sizes.base, WARNING).font_weight(FontWeight::MEDIUM))
                .children(about.map(|about| line(about, sizes.sm, theme.colors.foreground_muted))),
        )
        .children(buttons)
        .into_any_element()
}

/// The same amber in all themes.
const WARNING: Color = Color::hex(0xf59e0b);

fn button(
    (name, label): (Name, &'static str),
    glyph: Option<Icon>,
    window: &Window,
    cx: &App,
) -> Control {
    let (theme, sizing) = (cx.theme(), sizing(window, cx));
    let (height, side) = match sizing {
        Sizing::Pointer => (px(32.), px(16.)),
        Sizing::Touch => (px(44.), px(24.)),
    };
    let (size, color) = (theme.font_sizes.base, theme.colors.foreground);
    let glyph = glyph.map(|glyph| glyph.draw(icon::SM, Sizing::Pointer).text_color(color));
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .h(height)
        .px(side)
        .flex()
        .items_center()
        .gap_2()
        .rounded(radius::FULL)
        .border_1()
        .border_color(theme.colors.border_accent)
        .text_size(size)
        .line_height(line_height(size, window))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .active(|button| button.opacity(0.85))
        .children(glyph)
        .child(tight(label));
    Control::new(name, button, Ring::Around(radius::FULL))
}
