//! On a phone, tool calls do not open in the chat but in sheets: one for the calls of a group, and
//! one for the details of a call, which can come over the first one.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    Context, Div, Entity, Pixels, Point, ScrollHandle, Stateful, WeakEntity, Window, div, px,
};
use paseo_chat::{Group, Item, Told};
use paseo_ui::icon::Icon;
use paseo_ui::sheet::{Closed, Cover};

use crate::details::{self, Of, Room};
use crate::names;
use crate::texts::{Shelf, Texts};
use crate::view::ChatView;
use crate::work::icon;

/// Beside the calls of a group. They go beyond it, as they do in the chat.
const BESIDE: Pixels = px(13.);

/// Both sheets.
pub(crate) struct CallSheets {
    group: Entity<Calls>,
    group_sheet: Entity<Cover>,
    call: Entity<Call>,
    call_sheet: Entity<Cover>,
    /// A call that somebody pressed since the last picture.
    pressed: Option<(String, Told)>,
}

/// The calls of a group.
struct Calls {
    chat: WeakEntity<ChatView>,
    /// The one that was open last, because the sheet takes some time to leave.
    group: Option<Arc<Group>>,
    scroll: ScrollHandle,
}

/// The details of a call as they were when it was pressed.
struct Call {
    shown: Option<Shown>,
    scroll: ScrollHandle,
}

struct Shown {
    id: String,
    told: Told,
    /// Not those of the chat, where the call may go away.
    texts: Entity<Texts>,
}

impl CallSheets {
    pub(crate) fn new(cx: &mut Context<ChatView>) -> Self {
        let chat = cx.weak_entity();
        let group = cx.new(|_| Calls {
            chat,
            group: None,
            scroll: ScrollHandle::new(),
        });
        let call = cx.new(|_| Call {
            shown: None,
            scroll: ScrollHandle::new(),
        });
        let group_sheet = cx.new(|cx| {
            let scroll = group.read(cx).scroll.clone();
            let (name, close) = (names::GROUP_SHEET, names::GROUP_SHEET_CLOSE);
            Cover::raised(name, close, (Icon::Wrench, ""), group.clone(), scroll, cx)
        });
        let call_sheet = cx.new(|cx| {
            let scroll = call.read(cx).scroll.clone();
            let (name, close) = (names::CALL_SHEET, names::CALL_SHEET_CLOSE);
            Cover::raised(name, close, (Icon::Wrench, ""), call.clone(), scroll, cx)
        });
        cx.subscribe(&group_sheet, |chat, _, Closed, cx| chat.group_left(cx))
            .detach();
        cx.observe(&call_sheet, |chat, sheet, cx| {
            if !sheet.read(cx).is_shown(cx) {
                chat.sheets.call.update(cx, |call, _| call.shown = None);
            }
        })
        .detach();
        Self {
            group,
            group_sheet,
            call,
            call_sheet,
            pressed: None,
        }
    }

    pub(crate) fn press(&mut self, id: String, told: Told) {
        self.pressed = Some((id, told));
    }

    pub(crate) fn draw(&self) -> [Entity<Cover>; 2] {
        // The later one is over the other.
        [self.group_sheet.clone(), self.call_sheet.clone()]
    }
}

impl ChatView {
    /// Somebody closed the sheet.
    fn group_left(&mut self, cx: &mut Context<Self>) {
        let group = self.sheets.group.read(cx).group.clone();
        if let Some(group) = group {
            self.opened.close_group(&group.id);
            cx.notify();
        }
    }

    /// The group that is open. There can be several after the window has become narrow.
    fn open_group(&self) -> Option<Arc<Group>> {
        self.rows().iter().rev().find_map(|row| match &row.item {
            Item::Group(group) if self.opened.has_group(&group.id) => Some(group.clone()),
            _ => None,
        })
    }

    /// Opens and closes the sheets, and tells them what is in them.
    pub(crate) fn follow_sheets(
        &mut self,
        is_compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !is_compact {
            self.sheets.pressed = None;
            return;
        }
        let sheet = self.sheets.group_sheet.clone();
        if let Some(group) = self.open_group() {
            let title = group.work.sentence();
            self.sheets
                .group
                .update(cx, |calls, cx| calls.show(group, cx));
            sheet.update(cx, |sheet, cx| {
                sheet.set_title(Icon::Wrench, title, cx);
                sheet.open(window, cx);
            });
        } else {
            sheet.update(cx, |sheet, cx| sheet.close(window, cx));
        }
        if let Some((id, told)) = self.sheets.pressed.take() {
            self.show_call(id, told, window, cx);
        }
    }

    fn show_call(&self, id: String, told: Told, window: &mut Window, cx: &mut Context<Self>) {
        let title = (icon(told.sign), told.label.clone());
        let texts = cx.new(|cx| Texts::new(self.album.clone(), cx));
        self.sheets.call.update(cx, |call, cx| {
            call.scroll.set_offset(Point::default());
            call.shown = Some(Shown { id, told, texts });
            cx.notify();
        });
        self.sheets.call_sheet.update(cx, |sheet, cx| {
            sheet.set_title(title.0, title.1, cx);
            sheet.open(window, cx);
        });
    }
}

fn scrolling(id: &'static str, scroll: &ScrollHandle) -> Stateful<Div> {
    div()
        .id(id)
        .size_full()
        .overflow_y_scroll()
        .track_scroll(scroll)
}

impl Calls {
    /// It goes to the last call each time that something comes in.
    fn show(&mut self, group: Arc<Group>, cx: &mut Context<Self>) {
        if self.group.as_ref() != Some(&group) {
            self.group = Some(group);
            self.scroll.scroll_to_bottom();
            cx.notify();
        }
    }
}

impl Render for Calls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = div().px(BESIDE).py_2();
        let (Some(chat), Some(group)) = (self.chat.upgrade(), &self.group) else {
            return scrolling("calls", &self.scroll);
        };
        let work = chat.read(cx).work(&chat, true);
        let last = group.calls.len().saturating_sub(1);
        let calls = group.calls.iter().enumerate();
        let calls = calls.filter_map(|(at, call)| {
            let drawn = work.call(call, false, window, cx)?;
            let below = if at == last { px(16.) } else { px(4.) };
            Some(div().pb(below).child(drawn))
        });
        let content = content.children(calls.collect::<Vec<_>>());
        scrolling("calls", &self.scroll).child(content)
    }
}

impl Render for Call {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let insets = window.insets();
        let below = (insets.safe_area.bottom - insets.ime.bottom).max(px(0.));
        let content = self.shown.as_ref().map(|shown| {
            let of = Of {
                name: names::CALL_SHEET,
                shelf: Shelf {
                    texts: shown.texts.clone(),
                    row: shown.id.clone().into(),
                },
                growth: None,
            };
            details::details(&of, &shown.told, Room::SHEET, window, cx)
        });
        let content = scrolling("call", &self.scroll).children(content);
        div().size_full().pb(below).child(content)
    }
}
