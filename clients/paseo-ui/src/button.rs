//! Buttons, those that are only an icon and those with a text.

use gpui::prelude::*;
use gpui::{
    App, Div, FontWeight, MouseButton, Pixels, Role, SharedString, Stateful, Window, div, px,
};

use crate::color::Color;
use crate::control::{Control, PALE, Ring};
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::loader::{SpinnerSize, spinner, spinner_of};
use crate::names::{Name, Named};
use crate::shortcut::{Keyboard, Shortcut};
use crate::theme::{ActiveTheme, Theme, icon, radius};
use crate::tight::tight;

/// Where a button is, which decides its size and shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// At the top of a region.
    Header,
    /// In the row at the bottom of the sidebar.
    Footer,
    /// Beside the title of a section.
    Section,
    /// At the end of a row in a list.
    Row,
    /// Among others in a round bar that floats over a list.
    Capsule,
    /// At the top of a sheet. Its icon keeps its color.
    Sheet,
    /// In the corner of a block of text, or in the bar over a panel.
    Block,
    /// As [`Self::Block`], where an icon has less room than others on phones.
    Narrow,
    /// Over a picture that covers the window.
    Picture,
}

impl Place {
    /// The size of the button and of its icon.
    fn sizes(self, sizing: Sizing) -> (Pixels, Pixels) {
        match (self, sizing) {
            (Self::Header | Self::Sheet, Sizing::Pointer) => (px(26.), icon::MD),
            (Self::Footer, Sizing::Pointer) => (px(28.), icon::MD),
            (Self::Section, Sizing::Pointer) => (px(28.), icon::SM),
            (Self::Row | Self::Block | Self::Narrow | Self::Picture, Sizing::Pointer) => {
                (px(20.), icon::SM)
            }
            (Self::Capsule, _) => (px(40.), icon::TOUCH_LG),
            (Self::Narrow, Sizing::Touch) => (px(44.), icon::MD),
            (_, Sizing::Touch) => (px(44.), icon::TOUCH_MD),
        }
    }

    pub fn size(self, sizing: Sizing) -> Pixels {
        self.sizes(sizing).0
    }

    pub fn glyph(self, sizing: Sizing) -> Pixels {
        self.sizes(sizing).1
    }
}

/// A button and its icon, whose `color` turns into the foreground's under a mouse.
pub fn icon_button(
    (name, label): (Name, impl Into<SharedString>),
    drawing: Icon,
    color: Color,
    place: Place,
    sizing: Sizing,
    theme: &Theme,
) -> Control {
    let glyph = place.glyph(sizing);
    // Its two boxes fill more of the square than the other icons.
    let glyph = match (drawing, place) {
        (Icon::Server, Place::Footer) => glyph - px(1.),
        _ => glyph,
    };
    let drawing = drawing.draw(glyph, sizing).text_color(color).when(
        !matches!(place, Place::Block | Place::Narrow | Place::Sheet),
        |drawing| {
            drawing.group_hover(name.as_str().to_owned(), |style| {
                style.text_color(theme.colors.foreground)
            })
        },
    );
    button_around((name, label), drawing, place, sizing, theme)
}

/// The same around something else than an icon.
pub(crate) fn button_around(
    (name, label): (Name, impl Into<SharedString>),
    content: impl IntoElement,
    place: Place,
    sizing: Sizing,
    theme: &Theme,
) -> Control {
    let ring = match place {
        Place::Header | Place::Row | Place::Block | Place::Narrow | Place::Picture => {
            Ring::Inside(radius::MD)
        }
        Place::Footer => Ring::Around(px(0.)),
        Place::Section => Ring::Missing,
        Place::Capsule | Place::Sheet => Ring::Inside(radius::FULL),
    };
    let size = place.size(sizing);
    let button = frame((name.clone(), label), place, size, theme).child(content);
    Control::new(name, button, ring)
}

/// In place of an [`icon_button`] while what it started goes on. Nobody can press it.
pub fn busy_button(
    (name, label): (Name, impl Into<SharedString>),
    place: Place,
    sizing: Sizing,
    theme: &Theme,
) -> Control {
    let (size, glyph) = place.sizes(sizing);
    let spinner = Name::of(name.as_str(), "spinner");
    let spinner = spinner_of(spinner, glyph, theme.colors.foreground_muted);
    let button = frame((name.clone(), label), place, size, theme).child(spinner);
    Control::new(name, button, Ring::Missing).disabled(true)
}

/// The height of what floats over something that scrolls.
pub const FLOATING: Pixels = px(48.);

/// A round button that floats in the corner of something.
pub fn floating_button(
    (name, label): (Name, impl Into<SharedString>),
    drawing: Icon,
    theme: &Theme,
) -> Control {
    let pressed = theme.colors.surface3;
    let drawing = drawing.draw(icon::TOUCH_LG, Sizing::Touch);
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label.into())
        .occlude()
        .size(FLOATING)
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::FULL)
        .border_1()
        .border_color(theme.colors.border_accent)
        .bg(theme.colors.surface2)
        .active(move |button| button.bg(pressed))
        .child(drawing.text_color(theme.colors.foreground));
    Control::new(name, button, Ring::Around(radius::FULL))
}

/// As [`floating_button`], with a text beside the icon.
pub fn floating_text_button(
    name: Name,
    label: impl Into<SharedString>,
    drawing: Icon,
    window: &Window,
    theme: &Theme,
) -> Control {
    let (label, size) = (label.into(), theme.font_sizes.base);
    let line = line_height(size, window);
    floating_button((name, label.clone()), drawing, theme)
        .w_auto()
        .min_w(FLOATING)
        .px_4()
        .gap_2()
        .text_size(size)
        .line_height(line)
        .text_color(theme.colors.foreground)
        .child(label)
}

/// A small text that can be pressed, without a frame.
pub fn ghost_button(
    named: (Name, impl Into<SharedString>),
    sizing: Sizing,
    window: &Window,
    theme: &Theme,
) -> Control {
    running_ghost_button(named, false, sizing, window, theme)
}

/// While what it began `is_running`, something turns in it, and a press does nothing.
pub fn running_ghost_button(
    (name, label): (Name, impl Into<SharedString>),
    is_running: bool,
    sizing: Sizing,
    window: &Window,
    theme: &Theme,
) -> Control {
    let label = label.into();
    let size = theme.font_sizes.sm;
    let muted = theme.colors.foreground_muted;
    let bright = theme.colors.foreground;
    let ring = is_running.then(|| {
        let name = Name::of(name.as_str(), "spinner");
        spinner(name, SpinnerSize::Small, muted)
    });
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label.clone())
        .h(match sizing {
            Sizing::Pointer => px(28.),
            Sizing::Touch => px(32.),
        })
        .px(px(13.))
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .rounded(radius::FULL)
        .text_size(size)
        .line_height(line_height(size, window))
        .font_weight(FontWeight::MEDIUM)
        .text_color(muted)
        .when(!is_running, |button| {
            button
                .hover(move |button| button.text_color(bright))
                .active(|button| button.opacity(0.85))
        })
        .children(ring)
        .child(tight(label));
    Control::new(name, button, Ring::Around(radius::FULL)).disabled(is_running)
}

/// A button in a header, for something that is not an icon of Lucide.
pub fn header_button(named: (Name, &'static str), sizing: Sizing, theme: &Theme) -> Stateful<Div> {
    frame(named, Place::Header, Place::Header.size(sizing), theme)
}

fn frame(
    (name, label): (Name, impl Into<SharedString>),
    place: Place,
    size: Pixels,
    theme: &Theme,
) -> Stateful<Div> {
    let highlight = theme.colors.interaction_highlight;
    let button = div()
        .group(name.as_str().to_owned())
        .named(name)
        .role(Role::Button)
        .aria_label(label)
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        // Otherwise pressing it would also move the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .active(move |style| style.bg(highlight));
    match place {
        Place::Header | Place::Section | Place::Row | Place::Block | Place::Narrow => button
            .rounded(radius::MD)
            .hover(move |style| style.bg(highlight)),
        Place::Footer => button.rounded(radius::FULL),
        Place::Picture => {
            let color = theme.colors.surface2;
            button
                .rounded(radius::MD)
                .bg(color)
                .active(move |style| style.bg(color))
        }
        Place::Capsule | Place::Sheet => button
            .rounded(radius::FULL)
            .hover(move |style| style.bg(highlight)),
    }
}

/// How large a button with a text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    /// In a row or a short message.
    Small,
}

impl Look {
    pub(crate) fn height(self, sizing: Sizing) -> Pixels {
        match (self, sizing) {
            (Self::Small, Sizing::Touch) => px(32.),
            (Self::Small, Sizing::Pointer) => px(28.),
        }
    }
}

/// Whether a button can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    Ready,
    /// It is pale, and a press does nothing.
    Disabled,
    /// The same, while something turns in it.
    Running,
}

/// A button for something that is not the first choice.
pub(crate) fn text_button(
    (name, label): (Name, SharedString),
    look: Look,
    shortcut: Option<Shortcut>,
    state: Use,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Control {
    let theme = cx.theme();
    let size = theme.font_sizes.sm;
    let line = line_height(size, window);
    let (back, front) = (theme.colors.surface3, theme.colors.foreground);
    let is_ready = state == Use::Ready;
    // A browser fades the button as a whole. GPUI would fade the letters once more than what is
    // behind them.
    let (back, front) = match is_ready {
        true => (back, front),
        false => {
            let pale = |color: Color| color.over(theme.colors.surface0, PALE);
            (pale(back), pale(front))
        }
    };
    let ring = (state == Use::Running).then(|| {
        let name = Name::of(name.as_str(), "spinner");
        spinner(name, SpinnerSize::Small, front)
    });
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label.clone())
        .min_h(look.height(sizing))
        .px_3()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded(radius::FULL)
        .border_1()
        .border_color(back)
        .bg(back)
        .text_size(size)
        .line_height(line)
        .font_weight(FontWeight::MEDIUM)
        .text_color(front)
        .when(is_ready, |button| {
            button.active(|style| style.opacity(0.85))
        })
        .children(ring)
        .child(label)
        .children(shortcut.map(|shortcut| {
            // The badge has room around it, which would come on top of the gap.
            shortcut.badge(Keyboard::of(cx), line, theme).ml(px(-4.))
        }));
    Control::new(name, button, Ring::Around(radius::FULL)).inert(!is_ready)
}
