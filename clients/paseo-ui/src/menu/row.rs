//! A line of a menu that whoever opens it draws, as in a list of what an agent started.

use std::fmt;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Role, SharedString, Stateful, Window, div, px};

use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::pointer::sizing;
use crate::theme::{ActiveTheme, radius};

/// Draws what is in a row, from left to right. The name is that of the row's group, for what looks
/// different while the mouse is on the row.
pub type Draw = Rc<dyn Fn(&SharedString, &Window, &App) -> Vec<AnyElement>>;

#[derive(Clone)]
pub struct Row<A> {
    name: Name,
    label: SharedString,
    /// `None` for a row that is only there to read.
    pub(super) action: Option<A>,
    pub(super) stays_open: bool,
    draw: Draw,
}

impl<A> Row<A> {
    /// `label` is what a screen reader says.
    pub fn new(name: Name, label: impl Into<SharedString>, action: A, draw: Draw) -> Self {
        Self {
            name,
            label: label.into(),
            action: Some(action),
            stays_open: false,
            draw,
        }
    }

    /// One that nobody can press, among or instead of those that do something.
    pub fn to_read(name: Name, label: impl Into<SharedString>, draw: Draw) -> Self {
        Self {
            name,
            label: label.into(),
            action: None,
            stays_open: false,
            draw,
        }
    }

    /// Whether the menu stays open after a press.
    #[must_use]
    pub fn stays_open(mut self, stays_open: bool) -> Self {
        self.stays_open = stays_open;
        self
    }

    pub(super) fn draw(&self, is_active: bool, window: &Window, cx: &App) -> Stateful<Div> {
        let filled = cx.theme().colors.surface2;
        let (height, inside) = match sizing(window, cx) {
            Sizing::Pointer => (px(32.), px(4.)),
            Sizing::Touch => (px(44.), px(8.)),
        };
        let group = SharedString::from(self.name.as_str().to_owned());
        let content = (self.draw)(&group, window, cx);
        let row = div()
            .named(self.name.clone())
            .aria_label(self.label.clone())
            .group(group)
            .flex()
            .items_center()
            .gap_2()
            .min_h(height)
            .mx_1()
            .px_2()
            .py(inside)
            .rounded(radius::MD)
            .children(content);
        if self.action.is_none() {
            return row.role(Role::Group);
        }
        row.role(Role::MenuItem)
            .cursor_pointer()
            .hover(move |row| row.bg(filled))
            .active(move |row| row.bg(filled))
            // As in Paseo, nothing else shows where the keyboard is.
            .when(
                is_active,
                StatefulInteractiveElement::aria_active_descendant,
            )
    }
}

impl<A: fmt::Debug> fmt::Debug for Row<A> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("Row")
            .field("name", &self.name)
            .field("label", &self.label)
            .field("action", &self.action)
            .field("stays_open", &self.stays_open)
            .finish_non_exhaustive()
    }
}

/// What two rows draw can't be compared, so only one and the same is equal.
impl<A: PartialEq> PartialEq for Row<A> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.label == other.label
            && self.action == other.action
            && self.stays_open == other.stays_open
            && Rc::ptr_eq(&self.draw, &other.draw)
    }
}
