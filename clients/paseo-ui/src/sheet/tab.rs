//! What a wide window shows in a tab, over almost all of a narrow one.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Context, Div, Empty, Entity, EventEmitter, Role, SharedString,
    Subscription, Window, div, px,
};

use super::header::{Heading, heading};
use super::{Gone, Leave, Panel, Stops, panel};
use crate::control::Press;
use crate::names::{self, Name, Named};
use crate::pointer::sizing;
use crate::popup::{Opening, is_compact};

/// Its header moves it. What is below scrolls by itself.
pub(crate) const TALL: Stops = Stops::Tall(0.92);

/// The top of such a sheet, and of a page of a menu that looks like one.
pub struct TabHeader {
    /// It is 16 points high.
    pub mark: AnyElement,
    pub title: SharedString,
    /// Where it leads back to a list.
    pub back: Option<Press>,
    /// Before the button that closes it.
    pub actions: Vec<AnyElement>,
    pub close: Press,
}

impl TabHeader {
    /// With `body` below, which has room to the end of what a phone has not covered.
    pub fn over(self, body: impl IntoElement, window: &Window, cx: &App) -> Div {
        let title = self.title.clone();
        let words = Heading {
            mark: Some(self.mark),
            title: self.title,
            actions: self.actions,
            ..Heading::default()
        };
        let back = self.back.map(|back| ("Back", back));
        let close = Some((names::SHEET_CLOSE, self.close));
        let header = heading(words, back, close, sizing(window, cx), window, cx);
        let insets = window.insets();
        // The sheet leaves room for the keyboard.
        let below = (insets.safe_area.bottom - insets.ime.bottom).max(px(0.));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header.named(names::TAB_HEADER))
            .child(
                div()
                    .named(names::TAB_BODY)
                    .role(Role::Dialog)
                    .aria_label(title)
                    .flex_1()
                    .min_h_0()
                    .pb(below)
                    .child(body),
            )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabSheetEvent {
    /// The user closed it, and it is out of the window. Its owner lets go of it, or calls
    /// [`TabSheet::come_back`] if it has to stay, such as with changes that are not saved.
    Closed,
    /// It has gone after [`TabSheet::leave`].
    Left,
}

/// Draw it anywhere in what opens it. It is over everything else, and over the ones that are drawn
/// before it.
pub struct TabSheet {
    name: Name,
    /// It begins with a [`TabHeader`].
    content: AnyView,
    opening: Opening,
    panel: Entity<Panel>,
    is_leaving: bool,
    _panel: [Subscription; 2],
}

impl EventEmitter<TabSheetEvent> for TabSheet {}

impl TabSheet {
    /// It comes at once.
    pub fn new(
        name: Name,
        content: impl Into<AnyView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let panel = cx.new(|cx| Panel::new(TALL, cx));
        let mut sheet = Self {
            name,
            content: content.into(),
            opening: Opening::new(cx),
            is_leaving: false,
            _panel: [
                cx.observe(&panel, |_, _, cx| cx.notify()),
                cx.subscribe(&panel, |sheet, _, _: &Gone, cx| {
                    cx.emit(match sheet.is_leaving {
                        true => TabSheetEvent::Left,
                        false => TabSheetEvent::Closed,
                    });
                }),
            ],
            panel,
        };
        sheet.come_back(window, cx);
        sheet
    }

    /// Shows it again after it was closed.
    pub fn come_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.open(window, cx) {
            // What scrolls in it has nothing to do with it.
            self.panel
                .update(cx, |panel, cx| panel.open(gpui::ScrollHandle::new(), cx));
            cx.notify();
        }
    }

    /// As if the user had closed it.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.close(window, cx) {
            self.panel.update(cx, Panel::close);
            cx.notify();
        }
    }

    /// Takes it away without a way back, because what it shows is gone or somewhere else.
    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_leaving = true;
        self.close(window, cx);
        // There it is not drawn, so it would never arrive.
        if !is_compact(window) {
            self.panel.update(cx, Panel::hide);
        }
        if !self.panel.read(cx).is_shown() {
            cx.emit(TabSheetEvent::Left);
        }
    }
}

impl Render for TabSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // In a wide window, its owner makes a tab of it.
        if !is_compact(window) || !self.panel.read(cx).is_shown() {
            return Empty.into_any_element();
        }
        let own = cx.entity();
        let leave: Leave = Rc::new(move |window, cx| {
            own.update(cx, |own, cx| own.close(window, cx));
            true
        });
        let (content, focus) = (self.content.clone(), self.opening.focus().clone());
        let make = move |_: &mut Window, _: &mut App| {
            div()
                .track_focus(&focus)
                .size_full()
                .child(content.clone())
                .into_any_element()
        };
        panel(self.panel.clone(), self.name.clone(), leave, make).into_any_element()
    }
}
