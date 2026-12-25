//! The line of something that an agent did. It opens to show more.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, Pixels, Role, SharedString, Stateful, Transformation, Window, div,
    percentage, px, size,
};
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::names;
use crate::shimmer::Shimmer;

/// So far a badge goes beyond the column, so that its icon stands in line with the text.
const BEYOND: Pixels = px(13.);
const ICON_BOX: Pixels = px(22.);
/// One line of its text.
const LINE: Pixels = px(20.);
const GAP: Pixels = px(8.);

pub(crate) type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// How it looks when it is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// A box around the line and what it opens.
    Card,
    /// Only the line gets a background.
    Pill,
}

#[derive(IntoElement)]
pub(crate) struct Badge {
    pub(crate) name: Name,
    pub(crate) label: SharedString,
    /// What stands after the label.
    pub(crate) about: Option<SharedString>,
    pub(crate) icon: Icon,
    pub(crate) is_running: bool,
    pub(crate) has_failed: bool,
    pub(crate) is_open: bool,
    pub(crate) shape: Shape,
    /// Opens and closes it, if there is more to show.
    pub(crate) toggle: Option<Act>,
    /// Shows the file that it is about.
    pub(crate) open_file: Option<Act>,
    /// Set if it is open.
    pub(crate) details: Option<AnyElement>,
}

impl RenderOnce for Badge {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = SharedString::from(self.name.as_str().to_owned());
        let hovered = window.use_keyed_state(key, cx, |_, _| false);
        let is_hovered = *hovered.read(cx) && !Pointer::of(cx).is_finger();
        let details = self.details.take().map(|details| {
            let theme = cx.theme();
            div()
                .w_full()
                .overflow_hidden()
                .when(self.shape == Shape::Card, |card| {
                    card.rounded_b(radius::LG)
                        .border_1()
                        .border_t_0()
                        .border_color(theme.colors.border)
                })
                .child(details)
        });
        div()
            .mx(-BEYOND)
            .named(self.name.clone())
            .on_hover(move |is_over, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = *is_over;
                    cx.notify();
                });
            })
            .child(self.header(is_hovered, cx))
            .children(details)
    }
}

impl Badge {
    fn header(self, is_hovered: bool, cx: &App) -> Div {
        let colors = &cx.theme().colors;
        let (is_open, shape) = (self.is_open, self.shape);
        let open_file = self.open_file.clone().filter(|_| is_hovered);
        let open_file = open_file.map(|open| self.file_button(open, cx));
        div()
            .w_full()
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded(radius::LG)
            .border_1()
            .border_color(paseo_ui::color::Color::TRANSPARENT)
            .when(is_open, |header| header.bg(colors.surface_hover))
            .when(is_open && shape == Shape::Card, |header| {
                header.border_color(colors.border).rounded_b(px(0.))
            })
            .when(is_open && shape == Shape::Pill, |header| {
                header.rounded(radius::FULL)
            })
            .child(self.line(is_hovered || is_open, cx))
            .children(open_file)
    }

    /// The label, which is also the button that opens the rest.
    fn line(self, is_active: bool, cx: &App) -> AnyElement {
        let name = names::toggle(&self.name);
        let heard = match &self.about {
            Some(about) => format!("{} {about}", self.label),
            None => self.label.to_string(),
        };
        let line = div()
            .named(name.clone())
            .flex_1()
            .min_w_0()
            .px_2()
            .py_1()
            .flex()
            .items_center()
            .child(self.sign(is_active, cx))
            .child(self.texts(is_active, cx));
        let Some(toggle) = self.toggle else {
            return line.into_any_element();
        };
        let line = line
            .role(Role::Button)
            .aria_label(heard)
            .aria_expanded(self.is_open)
            .cursor_pointer()
            .active(|style| style.opacity(0.9));
        Control::new(name, line, Ring::Inside(radius::LG))
            .on_click(Box::new(move |_, window, cx| toggle(window, cx)))
            .into_any_element()
    }

    fn sign(&self, is_active: bool, cx: &App) -> Div {
        let colors = &cx.theme().colors;
        let sign = if is_active && self.toggle.is_some() {
            let turn = percentage(if self.is_open { 0.25 } else { 0. });
            let turned = Transformation::rotate(turn).with_scaling(size(1.3, 1.3));
            let chevron = Icon::ChevronRight
                .draw(icon::XS, Sizing::Pointer)
                .text_color(colors.foreground)
                .with_transformation(turned);
            div().ml(px(-4.)).child(chevron)
        } else {
            let (icon, color) = match (self.has_failed, is_active) {
                (true, _) => (Icon::TriangleAlert, colors.destructive.alpha(0.8)),
                (false, true) => (self.icon, colors.foreground),
                (false, false) => (self.icon, colors.foreground_muted),
            };
            let icon = icon.draw(icon::XS, Sizing::Pointer).text_color(color);
            div().ml(px(-1.)).child(icon)
        };
        div()
            .size(ICON_BOX)
            .flex_none()
            .mr_1()
            .flex()
            .items_center()
            .justify_center()
            .child(sign)
    }

    fn texts(&self, is_active: bool, cx: &App) -> Div {
        let theme = cx.theme();
        let (strong, muted) = (theme.colors.foreground, theme.colors.foreground_muted);
        let color = if is_active { strong } else { muted };
        let size = theme.font_sizes.base;
        let label = div()
            .flex_none()
            .whitespace_nowrap()
            .child(self.label.clone());
        let label = if self.is_running {
            label.text_color(strong).opacity(0.72)
        } else {
            label.text_color(color)
        };
        let about = self.about.clone().map(|about| {
            let about = one_line(&about);
            div()
                .ml(GAP)
                .min_w_0()
                .truncate()
                .text_color(color)
                .child(about)
        });
        let light = self.is_running.then(|| Shimmer {
            label: one_line(&self.label),
            about: self.about.as_ref().map(|about| one_line(about)),
            gap: GAP,
            size,
            line: LINE,
        });
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .overflow_hidden()
            .text_size(size)
            .line_height(LINE)
            .child(label)
            .children(about)
            .children(light)
    }

    fn file_button(&self, open: Act, cx: &App) -> Control {
        let colors = &cx.theme().colors;
        let name = names::open_file(&self.name);
        let group = SharedString::from(name.as_str().to_owned());
        let hovered = colors.foreground;
        let icon = Icon::FileSymlink
            .draw(icon::SM, Sizing::Pointer)
            .text_color(colors.foreground_muted)
            .group_hover(group.clone(), move |style| style.text_color(hovered));
        let button: Stateful<Div> = div()
            .named(name.clone())
            .group(group)
            .role(Role::Button)
            .aria_label("Open file")
            .cursor_pointer()
            .flex_none()
            .ml_1()
            .mr_2()
            .p_1()
            .rounded(radius::MD)
            .child(icon);
        Control::new(name, button, Ring::Inside(radius::MD))
            .on_click(Box::new(move |_, window, cx| open(window, cx)))
    }
}

/// As a browser shows text that has to fit into one line.
pub(crate) fn one_line(text: &str) -> SharedString {
    let words: Vec<_> = text.split_whitespace().collect();
    words.join(" ").into()
}
