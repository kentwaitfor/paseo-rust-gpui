//! A sheet with something that scrolls by itself, such as a tree. It is only for narrow windows.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyView, App, Context, Empty, Entity, EventEmitter, KeyDownEvent, Pixels, Role, ScrollHandle,
    SharedString, Subscription, Window, div, px,
};

use super::header::{Heading, heading};
use super::{Leave, Panel, Stops, panel};
use crate::control::Press;
use crate::icon::Icon;
use crate::names::{self, Name};
use crate::pointer::sizing;
use crate::popup::{Opening, is_compact};
use crate::theme::ActiveTheme;

const STOPS: Stops = Stops::Two(0.65, 0.9);
const RAISED_STOPS: Stops = Stops::Two(0.6, 0.95);

/// It begins to leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed;

/// Draw it anywhere in what opens it. It is over everything else.
pub struct Cover {
    name: Name,
    icon: Icon,
    title: SharedString,
    content: AnyView,
    /// How far the content is scrolled. At its start, a finger drags the sheet instead.
    scroll: ScrollHandle,
    /// The name of its button to close, if it is raised.
    raised: Option<Name>,
    opening: Opening,
    panel: Entity<Panel>,
    _panel: Subscription,
}

impl EventEmitter<Closed> for Cover {}

impl Cover {
    pub fn new(
        name: Name,
        (icon, title): (Icon, impl Into<SharedString>),
        content: impl Into<AnyView>,
        scroll: ScrollHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with(
            STOPS,
            (name, None),
            (icon, title.into()),
            content.into(),
            scroll,
            cx,
        )
    }

    /// One that is lighter and gets higher, as for tool calls. What is in it has all the room to the
    /// end of the window, also where a phone has its own things. `close` is the name of its button.
    pub fn raised(
        name: Name,
        close: Name,
        (icon, title): (Icon, impl Into<SharedString>),
        content: impl Into<AnyView>,
        scroll: ScrollHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = (icon, title.into());
        Self::with(
            RAISED_STOPS,
            (name, Some(close)),
            title,
            content.into(),
            scroll,
            cx,
        )
    }

    fn with(
        stops: Stops,
        (name, raised): (Name, Option<Name>),
        (icon, title): (Icon, SharedString),
        content: AnyView,
        scroll: ScrollHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let panel = cx.new(|cx| Panel::new(stops, cx));
        Self {
            name,
            icon,
            title,
            content,
            scroll,
            raised,
            opening: Opening::new(cx),
            _panel: cx.observe(&panel, |_, _, cx| cx.notify()),
            panel,
        }
    }

    /// Whether something of it is in the window, also while it leaves.
    pub fn is_shown(&self, cx: &App) -> bool {
        self.opening.is_open() || self.panel.read(cx).is_shown()
    }

    pub fn set_title(
        &mut self,
        icon: Icon,
        title: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let title = title.into();
        if self.icon != icon || self.title != title {
            (self.icon, self.title) = (icon, title);
            cx.notify();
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
            cx.emit(Closed);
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
        let raised = self.raised.clone();
        let is_raised = raised.is_some();
        let make = move |window: &mut Window, cx: &mut App| {
            let insets = window.insets();
            let below: Pixels = (insets.safe_area.bottom - insets.ime.bottom).max(px(0.));
            let colors = &cx.theme().colors;
            let icon = if is_raised {
                (icon, colors.foreground)
            } else {
                (icon, colors.foreground_muted)
            };
            let (from_button, from_key) = (from_button.clone(), from_button.clone());
            let press: Press = Box::new(move |_, window, cx| {
                from_button(window, cx);
            });
            let close = (raised.clone().unwrap_or(names::SHEET_CLOSE), press);
            let sizing = sizing(window, cx);
            let words = Heading {
                icon: Some(icon),
                title: title.clone(),
                ..Heading::default()
            };
            let header = heading(words, None, Some(close), sizing, window, cx);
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
                .when(!is_raised, |own| own.pb(below))
                .flex()
                .flex_col()
                .child(header)
                .child(div().flex_1().min_h_0().child(content.clone()))
                .into_any_element()
        };
        let drawing = panel(self.panel.clone(), self.name.clone(), leave, make);
        if is_raised {
            drawing.raised().into_any_element()
        } else {
            drawing.into_any_element()
        }
    }
}
