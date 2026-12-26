//! A sheet with something that scrolls by itself, such as a tree. It is only for narrow windows.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyView, App, Context, Empty, Entity, KeyDownEvent, Pixels, Role, ScrollHandle, SharedString,
    Subscription, Window, div, px,
};

use super::header::{Heading, heading};
use super::{Leave, Panel, Stops, panel};
use crate::icon::Icon;
use crate::names::Name;
use crate::pointer::sizing;
use crate::popup::{Opening, is_compact};

const STOPS: Stops = Stops::Two(0.65, 0.9);

/// Draw it anywhere in what opens it. It is over everything else.
pub struct Cover {
    name: Name,
    icon: Icon,
    title: SharedString,
    content: AnyView,
    /// How far the content is scrolled. At its start, a finger drags the sheet instead.
    scroll: ScrollHandle,
    opening: Opening,
    panel: Entity<Panel>,
    _panel: Subscription,
}

impl Cover {
    pub fn new(
        name: Name,
        (icon, title): (Icon, impl Into<SharedString>),
        content: impl Into<AnyView>,
        scroll: ScrollHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let panel = cx.new(|cx| Panel::new(STOPS, cx));
        Self {
            name,
            icon,
            title: title.into(),
            content: content.into(),
            scroll,
            opening: Opening::new(cx),
            _panel: cx.observe(&panel, |_, _, cx| cx.notify()),
            panel,
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.open(window, cx) {
            let scroll = self.scroll.clone();
            self.panel.update(cx, |panel, cx| panel.open(scroll, cx));
            cx.notify();
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.close(window, cx) {
            self.panel.update(cx, Panel::close);
            cx.notify();
        }
    }
}

impl Render for Cover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_shown = self.panel.read(cx).is_shown();
        if !is_compact(window) {
            if self.opening.close(window, cx) || is_shown {
                self.panel.update(cx, Panel::hide);
            }
            return Empty.into_any_element();
        }
        if !self.opening.is_open() && !is_shown {
            return Empty.into_any_element();
        }
        let own = cx.entity();
        let leave: Leave = Rc::new(move |window, cx| {
            own.update(cx, |own, cx| own.close(window, cx));
            true
        });
        let (icon, title) = (self.icon, self.title.clone());
        let (content, focus) = (self.content.clone(), self.opening.focus().clone());
        let from_button = leave.clone();
        let make = move |window: &mut Window, cx: &mut App| {
            let insets = window.insets();
            let below: Pixels = (insets.safe_area.bottom - insets.ime.bottom).max(px(0.));
            let (from_button, from_key) = (from_button.clone(), from_button.clone());
            let close = Box::new(move |_: &_, window: &mut Window, cx: &mut App| {
                from_button(window, cx);
            });
            let sizing = sizing(window, cx);
            let words = Heading {
                icon: Some(icon),
                title: title.clone(),
                ..Heading::default()
            };
            let header = heading(words, None, close, sizing, window, cx);
            div()
                .id("cover")
                .role(Role::Dialog)
                .aria_label(title.clone())
                .track_focus(&focus)
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        from_key(window, cx);
                        cx.stop_propagation();
                    }
                })
                .size_full()
                .pb(below)
                .flex()
                .flex_col()
                .child(header)
                .child(div().flex_1().min_h_0().child(content.clone()))
                .into_any_element()
        };
        panel(self.panel.clone(), self.name.clone(), leave, make).into_any_element()
    }
}
