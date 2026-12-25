//! A theme to choose, with a small sketch of the app in its colors.

use gpui::prelude::*;
use gpui::{App, Div, Entity, Pixels, Role, Stateful, Window, div, px, relative};
use paseo_settings::ThemeChoice;
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, Preference, Theme, ThemeName, prefer, radius};

use crate::choices::{Choices, preference};
use crate::names;
use paseo_ui::card::line;

/// In Paseo's order, which begins with the choice of a new app.
const OFFERED: [(ThemeChoice, &str); 9] = [
    (ThemeChoice::Auto, "System"),
    (ThemeChoice::Light, "Light"),
    (ThemeChoice::Dark, "Dark"),
    (ThemeChoice::Zinc, "Zinc"),
    (ThemeChoice::Midnight, "Midnight"),
    (ThemeChoice::Claude, "Claude"),
    (ThemeChoice::Ghostty, "Ghostty"),
    (ThemeChoice::Nikus, "Nikus"),
    (ThemeChoice::PureBlack, "Pure black"),
];

/// Within the frame's line.
const CORNER: Pixels = px(5.);

/// All themes. A press on one keeps it and shows it at once.
pub fn theme_tiles(
    choices: &Entity<Choices>,
    is_compact: bool,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<> {
    let choose = |choice| -> Press {
        let choices = choices.clone();
        Box::new(move |_, window, cx| {
            choose_theme(&choices, choice, window, cx);
        })
    };
    let chosen = choices.read(cx).settings().theme;
    themes(chosen, is_compact, choose, cx.theme(), window)
}

/// Keeps the theme, and shows it.
pub fn choose_theme(choices: &Entity<Choices>, theme: ThemeChoice, window: &Window, cx: &mut App) {
    choices.update(cx, |choices, cx| {
        choices.change(|settings| settings.theme = theme, cx);
    });
    prefer(preference(theme), window, cx);
}

fn themes(
    chosen: ThemeChoice,
    is_compact: bool,
    choose: impl Fn(ThemeChoice) -> Press,
    theme: &Theme,
    window: &Window,
) -> Stateful<Div> {
    // As in Paseo, a theme that is gone shows as the system's.
    let chosen = match chosen {
        ThemeChoice::Plugin => ThemeChoice::Auto,
        chosen => chosen,
    };
    let share = if is_compact { 1. / 3. } else { 0.2 };
    let tiles = OFFERED.map(|(choice, label)| {
        let tile = tile(choice, label, choice == chosen, theme, window);
        div()
            .w(relative(share))
            .p_1()
            .child(tile.on_click(choose(choice)))
    });
    div()
        .named(names::text("themes"))
        .role(Role::RadioGroup)
        .aria_label("Theme")
        .flex()
        .flex_wrap()
        .m(px(-4.))
        .children(tiles)
}

fn tile(
    choice: ThemeChoice,
    label: &'static str,
    is_chosen: bool,
    theme: &Theme,
    window: &Window,
) -> Control {
    let (size, hovered) = (theme.font_sizes.sm, theme.colors.surface2);
    let name = names::theme(choice.as_str());
    let sketch = match preference(choice) {
        Preference::Auto => both(),
        Preference::Always(name) => sketch(&name.theme(), Corners::All),
    };
    let tile = div()
        .named(name.clone())
        .role(Role::RadioButton)
        .aria_label(label)
        .aria_selected(is_chosen)
        .p_1()
        .flex()
        .flex_col()
        .gap_1()
        .rounded(radius::LG)
        .border_2()
        .border_color(if is_chosen {
            theme.colors.accent
        } else {
            Color::TRANSPARENT
        })
        .when(!is_chosen, |tile| tile.hover(move |tile| tile.bg(hovered)))
        .child(
            div()
                .rounded(radius::MD)
                .border_1()
                .border_color(theme.colors.border)
                .child(sketch),
        )
        .child(
            div()
                .named(names::text(label))
                .mx_1()
                .text_size(size)
                .line_height(line(size, window))
                .line_clamp(2)
                .text_color(theme.colors.foreground)
                .child(label),
        );
    Control::new(name, tile, Ring::Around(radius::LG))
}

/// GPUI doesn't cut what is inside of round corners, so the parts are round themselves.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Corners {
    All,
    Right,
}

fn frame() -> Div {
    let mut frame = div().w_full().flex();
    frame.style().aspect_ratio = Some(16. / 9.);
    frame
}

/// The sidebar, a few lines of text and a message, in the colors of `theme`.
fn sketch(theme: &Theme, corners: Corners) -> Div {
    let colors = &theme.colors;
    let line = |share| {
        div()
            .w(relative(share))
            .h(px(3.))
            .rounded(px(1.5))
            .bg(colors.foreground_muted)
            .opacity(0.6)
    };
    let sidebar = div()
        .w(px(24.))
        .flex_none()
        .px_1()
        .py(px(5.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .when(corners != Corners::Right, |bar| bar.rounded_l(CORNER))
        .bg(colors.surface_sidebar)
        .children([line(1.), line(0.6), line(0.8)]);
    let main = div()
        .flex_1()
        .min_w_0()
        .p(px(5.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .w(relative(0.55))
                .h(px(4.))
                .rounded(px(2.))
                .bg(colors.foreground),
        )
        .children([line(0.9), line(0.65)])
        .child(
            div()
                .mt_auto()
                .self_end()
                .w(relative(0.45))
                .h(px(7.))
                .rounded(px(3.5))
                .bg(colors.accent),
        );
    frame()
        .map(|frame| match corners {
            Corners::All => frame.rounded(CORNER),
            Corners::Right => frame.rounded_r(CORNER),
        })
        .bg(colors.surface0)
        .child(sidebar)
        .child(main)
}

/// The left half is light and the right half dark.
fn both() -> Div {
    let dark = sketch(&ThemeName::Dark.theme(), Corners::Right);
    let half = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(relative(0.5))
        .w(relative(0.5))
        .overflow_hidden()
        // As wide as the whole, of which only the right half shows.
        .child(div().w(relative(2.)).ml(relative(-1.)).child(dark));
    let light = sketch(&ThemeName::Light.theme(), Corners::All);
    frame().relative().child(light).child(half)
}
