//! Tells what went wrong, or what to look at.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, FontWeight, Role, SharedString, Stateful, Window, div, px};

use crate::color::Color;
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, icon, radius};

const AMBER: Color = Color::hex(0xf59e0b);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Success,
    Warning,
    Error,
}

/// How much room is around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Small,
    Medium,
}

/// A frame with a title, a text and what can be done.
pub struct Alert {
    name: Name,
    kind: Kind,
    size: Size,
    title: SharedString,
    text: SharedString,
    body: Option<AnyElement>,
    actions: Vec<AnyElement>,
}

impl Alert {
    pub fn new(
        name: Name,
        (kind, size): (Kind, Size),
        title: impl Into<SharedString>,
        text: impl Into<SharedString>,
    ) -> Self {
        Self {
            name,
            kind,
            size,
            title: title.into(),
            text: text.into(),
            body: None,
            actions: vec![],
        }
    }

    /// Stands where the text would be, with a look of its own.
    #[must_use]
    pub fn body(mut self, body: AnyElement) -> Self {
        self.body = Some(body);
        self
    }

    /// Buttons below the text.
    #[must_use]
    pub fn actions(mut self, actions: Vec<AnyElement>) -> Self {
        self.actions = actions;
        self
    }

    pub fn draw(self, window: &Window, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let (color, glyph) = match self.kind {
            Kind::Success => (theme.colors.signals.status_success, Icon::CircleCheck),
            Kind::Warning => (AMBER, Icon::TriangleAlert),
            Kind::Error => (theme.colors.destructive, Icon::CircleX),
        };
        let glyph_size = match self.size {
            Size::Small => icon::SM,
            Size::Medium => icon::MD,
        };
        let size = theme.font_sizes.base;
        let title = div()
            .named(crate::card::text_name(&self.title))
            .flex_1()
            .min_w_0()
            .font_weight(FontWeight::MEDIUM)
            .text_color(color)
            .child(self.title.clone());
        let lead = div()
            .flex()
            .items_center()
            .gap_3()
            .child(glyph.draw(glyph_size, Sizing::Pointer).text_color(color))
            .child(title);
        let actions =
            (!self.actions.is_empty()).then(|| div().mt_2().flex().gap_2().children(self.actions));
        let text = (!self.text.is_empty()).then(|| {
            div()
                .named(crate::card::text_name(&self.text))
                .text_color(theme.colors.foreground_muted)
                .child(self.text)
        });
        let body = self.body;
        let more = (text.is_some() || body.is_some() || actions.is_some()).then(|| {
            let more = div().ml(glyph_size + px(12.));
            more.children(text).children(body).children(actions)
        });
        div()
            .named(self.name)
            .role(Role::Alert)
            .aria_label(self.title)
            .flex_none()
            .map(|frame| match self.size {
                Size::Small => frame.py_3().px_4(),
                Size::Medium => frame.py_4().px_6(),
            })
            .rounded(radius::XL2)
            .border_1()
            .border_color(match self.kind {
                Kind::Success => theme.colors.border,
                Kind::Warning | Kind::Error => color.alpha(0.5),
            })
            .flex()
            .flex_col()
            .gap(px(2.))
            .text_size(size)
            .line_height(crate::card::line(size, window))
            .child(lead)
            .children(more)
    }
}

/// What went wrong, in one text.
pub fn error(
    name: Name,
    what: impl Into<SharedString>,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    error_with(name, what, vec![], window, cx)
}

/// As [`error`], with buttons below the text.
pub fn error_with(
    name: Name,
    what: impl Into<SharedString>,
    actions: Vec<AnyElement>,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let what = what.into();
    let theme = cx.theme();
    let color = theme.colors.destructive;
    let size = theme.font_sizes.base;
    let sign = Icon::CircleX.draw(icon::SM, Sizing::Pointer);
    let lead = div()
        .flex()
        .items_center()
        .gap_3()
        .child(sign.text_color(color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(size)
                .line_height(line_height(size, window))
                .text_color(theme.colors.foreground_muted)
                .child(what.clone()),
        );
    let actions = (!actions.is_empty()).then(|| {
        let left = icon::SM + px(12.);
        div().ml(left).mt_2().flex().gap_2().children(actions)
    });
    div()
        .named(name)
        .role(Role::Alert)
        .aria_label(what)
        .flex_none()
        .py_3()
        .px_4()
        .rounded(radius::XL2)
        .border_1()
        .border_color(color.alpha(0.5))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(lead)
        .children(actions)
}
