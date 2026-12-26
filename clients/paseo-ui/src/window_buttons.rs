//! The buttons that minimize, maximize and close the window, where the system draws none.

use gpui::prelude::*;
use gpui::{
    App, CursorStyle, Decorations, Div, MouseButton, Pixels, ResizeEdge, Role, SharedString,
    Stateful, Svg, Window, div, px, rgba, svg, white,
};

use crate::control::{Control, Ring};
use crate::font;
use crate::grab::{follow_mouse, moves_window, resizes_window};
use crate::names::{self, Name, Named};
use crate::theme::{ActiveTheme, Theme};

/// Where the window's own buttons are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowButtons {
    /// The system has them in a bar of its own, or there are none.
    Outside,
    /// At the left, over what the app draws, as on macOS.
    System,
    /// At the right, and the app draws them.
    Drawn,
}

/// Of each of the three.
const WIDTH: f32 = 36.;
/// How far they reach down, with the line below them.
pub(crate) const HEIGHT: f32 = 36.;
pub(crate) const ALL: f32 = WIDTH * 3.;
/// Where the mouse grabs the edge of a window that the system draws no frame around.
const GRIP: Pixels = px(4.);
const CORNER: Pixels = px(8.);

impl WindowButtons {
    pub(crate) fn of(window: &Window) -> Self {
        if cfg!(target_os = "macos") {
            Self::System
        } else if matches!(window.window_decorations(), Decorations::Client { .. }) {
            Self::Drawn
        } else {
            Self::Outside
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Glyph {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Glyph {
    fn draw(self) -> Svg {
        // As in Paseo's window-controls.tsx.
        let shape = match self {
            Self::Minimize => r#"<path d="M3 8H13"/>"#,
            Self::Maximize => r#"<rect x="3.5" y="3.5" width="9" height="9"/>"#,
            Self::Restore => {
                r#"<rect x="5.5" y="3.5" width="7" height="7"/><path d="M3.5 5.5V12.5M3 12.5H10.5"/>"#
            }
            Self::Close => r#"<path d="M4 4L12 12M12 4L4 12"/>"#,
        };
        let file = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.5">{shape}</svg>"##
        );
        svg().data(file.as_bytes()).size(px(14.)).flex_none()
    }
}

pub(crate) fn draw(window: &Window, theme: &Theme) -> Stateful<Div> {
    let (glyph, label) = if window.is_maximized() {
        (Glyph::Restore, "Restore window")
    } else {
        (Glyph::Maximize, "Maximize window")
    };
    let button = |name: Name, glyph: Glyph, label, press: fn(&mut Window)| {
        let closes = glyph == Glyph::Close;
        let color = theme.colors.foreground_muted;
        let highlight = if closes {
            rgba(0xe811_23e6)
        } else {
            theme.colors.interaction_highlight.into()
        };
        let group = name.shared();
        let surface = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(label)
            .group(group.clone())
            .w(px(WIDTH))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            // Otherwise the header below would move the window.
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .size(px(24.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .group_hover(group.clone(), |circle| circle.bg(highlight))
                    .child(glyph.draw().text_color(color).when(closes, |glyph| {
                        glyph.group_hover(group, |glyph| glyph.text_color(white()))
                    })),
            );
        Control::new(name, surface, Ring::Around(px(0.)))
            .on_click(Box::new(move |_, window, _| press(window)))
    };
    div()
        .named(names::WINDOW_BUTTONS)
        .absolute()
        .top_0()
        .right_0()
        .h(px(HEIGHT - 1.))
        .flex()
        .child(button(
            names::WINDOW_MINIMIZE,
            Glyph::Minimize,
            "Minimize window",
            |window| window.minimize_window(),
        ))
        .child(button(names::WINDOW_MAXIMIZE, glyph, label, |window| {
            window.zoom_window();
        }))
        .child(button(
            names::WINDOW_CLOSE,
            Glyph::Close,
            "Close window",
            Window::remove_window,
        ))
}

/// What the mouse grabs to make the window larger or smaller.
pub(crate) fn grips() -> impl Iterator<Item = Div> {
    use CursorStyle::{
        ResizeLeftRight, ResizeUpDown, ResizeUpLeftDownRight, ResizeUpRightDownLeft,
    };
    let grip = |edge, cursor| resizes_window(div().absolute().occlude().cursor(cursor), edge);
    [
        grip(ResizeEdge::Top, ResizeUpDown)
            .top_0()
            .left_0()
            .w_full()
            .h(GRIP),
        grip(ResizeEdge::Bottom, ResizeUpDown)
            .bottom_0()
            .left_0()
            .w_full()
            .h(GRIP),
        grip(ResizeEdge::Left, ResizeLeftRight)
            .left_0()
            .top_0()
            .h_full()
            .w(GRIP),
        grip(ResizeEdge::Right, ResizeLeftRight)
            .right_0()
            .top_0()
            .h_full()
            .w(GRIP),
        grip(ResizeEdge::TopLeft, ResizeUpLeftDownRight)
            .top_0()
            .left_0()
            .size(CORNER),
        grip(ResizeEdge::TopRight, ResizeUpRightDownLeft)
            .top_0()
            .right_0()
            .size(CORNER),
        grip(ResizeEdge::BottomLeft, ResizeUpRightDownLeft)
            .bottom_0()
            .left_0()
            .size(CORNER),
        grip(ResizeEdge::BottomRight, ResizeUpLeftDownRight)
            .bottom_0()
            .right_0()
            .size(CORNER),
    ]
    .into_iter()
}

/// Fills a window that shows only one thing, with a bar for its title where the system draws none.
pub fn window_with(
    title: SharedString,
    content: impl IntoElement,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let is_drawn = WindowButtons::of(window) == WindowButtons::Drawn && !window.is_fullscreen();
    let bar = is_drawn.then(|| {
        let title = div().min_w_0().truncate().child(title);
        moves_window(div())
            .relative()
            .flex_none()
            .h(px(HEIGHT))
            .pl_3()
            .pr(px(ALL))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(theme.colors.border)
            .text_size(theme.font_sizes.sm)
            .child(title)
            .child(draw(window, theme))
    });
    let has_grips = is_drawn && !window.is_maximized();
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .font_family(font::interface(cx))
        .bg(theme.colors.surface0)
        .text_color(theme.colors.foreground)
        .children(bar)
        .child(div().flex_1().min_h_0().child(content))
        .children(has_grips.then(grips).into_iter().flatten())
        .child(follow_mouse())
}
