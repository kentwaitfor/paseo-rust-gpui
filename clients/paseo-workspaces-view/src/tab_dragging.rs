//! Dragging a tab to another place in its row, to another pane or into a pane of its own.

use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Context, Pixels, Point, SharedString, Subscription, Window, deferred, div,
    point, px,
};
use paseo_ui::font::line_height;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, radius};
use paseo_workspaces::{PaneId, Spot, Subject, Tab, TabDrop, row_speed};

use crate::mark::{self, Backdrop};
use crate::names;
use crate::panes::{PanesEvent, PanesView};
use crate::tabs::{one_line, picture_of};

/// The mouse has to move further than this.
const STARTS: f64 = 8.;
const WIDEST: Pixels = px(200.);
/// Above and below what the picture of a tab shows, with its border.
const AROUND: Pixels = px(2. * (4. + 1.));

/// The user holds a tab.
pub(crate) struct TabGrab {
    tab: Tab,
    /// Where it was, with half of the space beside it.
    from: Bounds<Pixels>,
    pressed: Point<Pixels>,
    /// `None` until it moves.
    way: Option<Way>,
}

struct Way {
    pointer: Point<Pixels>,
    /// Whether the pointer has moved to the left and to the right.
    went: (bool, bool),
    seen: Instant,
    _escape: Subscription,
}

pub(crate) fn spot(bounds: Bounds<Pixels>) -> Spot {
    Spot {
        left: bounds.left().into(),
        top: bounds.top().into(),
        width: bounds.size.width.into(),
        height: bounds.size.height.into(),
    }
}

impl PanesView {
    /// The mouse went down on a tab.
    pub(crate) fn hold_tab(&mut self, tab: &Tab, pressed: Point<Pixels>) {
        let places = self.places.borrow();
        let all = places.rows.values().flatten();
        let own = all.filter(|(subject, _)| *subject == tab.subject);
        let from = own.map(|(_, spot)| Bounds {
            origin: point(px(spot.left as f32), px(spot.top as f32)),
            size: gpui::size(px(spot.width as f32), px(spot.height as f32)),
        });
        self.held = from.last().map(|from| TabGrab {
            tab: tab.clone(),
            from,
            pressed,
            way: None,
        });
    }

    /// The tab that the user drags now.
    pub(crate) fn dragged_tab(&self) -> Option<&Subject> {
        let held = self.held.as_ref()?;
        held.way.is_some().then_some(&held.tab.subject)
    }

    pub(crate) fn follow_tab(
        &mut self,
        to: Point<Pixels>,
        is_pressed: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(held) = &mut self.held else {
            return;
        };
        if !is_pressed {
            return self.leave_tab(cx);
        }
        if let Some(way) = &mut held.way {
            way.went.0 |= to.x < way.pointer.x;
            way.went.1 |= to.x > way.pointer.x;
            way.pointer = to;
        } else if (to - held.pressed).magnitude() > STARTS {
            let own = cx.weak_entity();
            held.way = Some(Way {
                pointer: to,
                went: (to.x < held.pressed.x, to.x > held.pressed.x),
                seen: cx.background_executor().now(),
                _escape: cx.intercept_keystrokes(move |event, _, cx| {
                    if event.keystroke.key == "escape" {
                        // The panes may be gone.
                        let _ = own.update(cx, |own, cx| own.leave_tab(cx));
                    }
                }),
            });
        } else {
            return;
        }
        cx.notify();
    }

    /// Everything stays as it was.
    pub(crate) fn leave_tab(&mut self, cx: &mut Context<Self>) {
        self.held = None;
        cx.notify();
    }

    pub(crate) fn drop_tab(&mut self, window: &Window, cx: &mut Context<Self>) {
        let drop = self.tab_drop(window, cx);
        if let Some(held) = self.held.take()
            && let Some(drop) = drop
        {
            let tab = held.tab.subject;
            cx.emit(PanesEvent::Dropped { tab, drop });
        }
        cx.notify();
    }

    /// What happens if the user lets the tab go now.
    /// It counts on what was drawn last, so it can't be asked while that changes.
    pub(crate) fn tab_drop(&self, window: &Window, cx: &Context<Self>) -> Option<TabDrop> {
        let held = self.held.as_ref()?;
        let way = held.way.as_ref()?;
        // What is beside the panes takes no tabs.
        if way.pointer.x > self.area.get().right() {
            return None;
        }
        let line = line_height(cx.theme().font_sizes.base, window);
        let shown = Bounds {
            origin: held.from.origin + (way.pointer - held.pressed),
            size: gpui::size(held.from.size.width.min(WIDEST), line + AROUND),
        };
        let pointer = (way.pointer.x.into(), way.pointer.y.into());
        let places = self.places.borrow();
        places.drop_of(&held.tab.subject, pointer, spot(shown))
    }

    /// Lets time pass. A row scrolls while the user holds a tab at one of its ends.
    pub(crate) fn scroll_row(&mut self, window: &Window, cx: &Context<Self>) {
        let now = cx.background_executor().now();
        let Some(way) = self.held.as_mut().and_then(|held| held.way.as_mut()) else {
            return;
        };
        let time = now.saturating_duration_since(way.seen);
        way.seen = now;
        let Some(TabDrop::InRow { pane, .. }) = &self.drop else {
            return;
        };
        let rows = self.scrolls.borrow();
        let Some(row) = rows.get(pane) else {
            return;
        };
        let bounds = row.bounds();
        let at = way.pointer.x - bounds.left();
        let speed = row_speed(at.into(), bounds.size.width.into(), way.went);
        let before = row.offset();
        let by = px((speed * time.as_secs_f64()) as f32);
        let most = row.max_offset().x.max(px(0.));
        let after = (before.x - by).clamp(-most, px(0.));
        row.set_offset(point(after, before.y));
        let has_more = match speed > 0. {
            true => after > -most,
            false => speed < 0. && after < px(0.),
        };
        if has_more {
            let own = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                let _ = own.update(cx, |_, cx| cx.notify());
            });
        }
    }

    /// What follows the pointer. The mouse feels nothing below it.
    pub(crate) fn draw_dragged(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let held = self.held.as_ref()?;
        let way = held.way.as_ref()?;
        let theme = cx.theme();
        let colors = &theme.colors;
        let base = theme.font_sizes.base;
        let group = SharedString::from(names::DRAGGED_TAB.as_str().to_owned());
        let backdrop = Backdrop::of_panel(group);
        let picture = picture_of(&held.tab, colors.foreground, &backdrop, theme);
        let title = held.tab.title.as_deref().map(one_line);
        let place = held.from.origin + (way.pointer - held.pressed) - self.area.get().origin;
        let ghost = div()
            .named(names::DRAGGED_TAB)
            .absolute()
            .left(place.x)
            .top(place.y)
            .w(held.from.size.width.min(WIDEST))
            .occlude()
            .cursor_default()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .rounded(radius::MD)
            .border_1()
            .border_color(colors.border_accent)
            .bg(colors.surface1)
            .child(mark::tab(picture, held.tab.state, &backdrop, theme))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(base)
                    .line_height(line_height(base, window))
                    .text_color(colors.foreground)
                    .child(title.unwrap_or_else(|| "Loading...".into())),
            );
        Some(deferred(ghost).into_any_element())
    }

    /// Where the mark for a dragged tab is in the row of a pane.
    pub(crate) fn mark_in(&self, pane: &PaneId) -> Option<usize> {
        match self.drop.as_ref()? {
            TabDrop::InRow { pane: own, place } if own == pane => Some(place.mark),
            _ => None,
        }
    }
}
