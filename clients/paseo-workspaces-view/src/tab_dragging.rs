//! Dragging a tab to another place in its row, to another pane or into a pane of its own.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Context, KeystrokeEvent, Pixels, Point, ScrollHandle, SharedString, Size,
    Subscription, Window, deferred, div, point, px, size,
};
use paseo_ui::control;
use paseo_ui::font::line_height;
use paseo_ui::names::Named;
use paseo_ui::shortcuts::TERMINAL;
use paseo_ui::theme::{ActiveTheme, radius};
use paseo_workspaces::{Arrow, PaneId, Scrolled, Spot, Subject, Tab, TabDrop, row_speed};
use web_time::Instant;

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
    /// The size of the window then. In another one everything is elsewhere.
    window: Size<Pixels>,
    by: By,
}

enum By {
    Mouse {
        pressed: Point<Pixels>,
        /// `None` until it moves.
        way: Option<Way>,
    },
    Keys {
        /// The left and the upper end of the picture of the tab.
        at: (f64, f64),
        /// The one that scrolls if it has to.
        row: Option<PaneId>,
        _keys: Subscription,
    },
}

struct Way {
    pointer: Point<Pixels>,
    /// Whether the pointer has moved to the left and to the right.
    went: (bool, bool),
    seen: Instant,
    _escape: Subscription,
}

impl TabGrab {
    /// How far the picture of the tab is from the tab. `None` until it moves.
    fn moved(&self) -> Option<Point<Pixels>> {
        match &self.by {
            By::Mouse { pressed, way } => Some(way.as_ref()?.pointer - *pressed),
            By::Keys {
                at: (left, top), ..
            } => Some(point(px(*left as f32), px(*top as f32)) - self.from.origin),
        }
    }

    fn way(&mut self) -> Option<&mut Way> {
        match &mut self.by {
            By::Mouse { way, .. } => way.as_mut(),
            By::Keys { .. } => None,
        }
    }

    const fn is_by_keys(&self) -> bool {
        matches!(self.by, By::Keys { .. })
    }
}

pub(crate) fn spot(bounds: Bounds<Pixels>) -> Spot {
    Spot {
        left: bounds.left().into(),
        top: bounds.top().into(),
        width: bounds.size.width.into(),
        height: bounds.size.height.into(),
    }
}

fn scrolled(rows: &RefCell<BTreeMap<PaneId, ScrollHandle>>, pane: &PaneId) -> Option<Scrolled> {
    let rows = rows.borrow();
    let row = rows.get(pane)?;
    let bounds = row.bounds();
    Some(Scrolled {
        left: bounds.left().into(),
        width: bounds.size.width.into(),
        by: (-row.offset().x).into(),
        most: row.max_offset().x.max(px(0.)).into(),
    })
}

impl PanesView {
    /// The mouse went down on a tab.
    pub(crate) fn hold_tab(&mut self, tab: &Tab, pressed: Point<Pixels>, window: &Window) {
        if self.is_held_by_keys() {
            return;
        }
        self.held = self.place_of(tab).map(|from| TabGrab {
            tab: tab.clone(),
            from,
            window: window.viewport_size(),
            by: By::Mouse { pressed, way: None },
        });
    }

    /// The keyboard takes hold of a tab. False if it can't, or has one already.
    pub(crate) fn lift_tab(&mut self, tab: &Tab, window: &Window, cx: &mut Context<Self>) -> bool {
        let is_free = !self.is_held_by_keys();
        let Some(from) = self.place_of(tab).filter(|_| is_free) else {
            return false;
        };
        let (own, here) = (cx.weak_entity(), window.window_handle());
        let _keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != here {
                return;
            }
            // The panes may be gone.
            let is_heard = own.update(cx, |own, cx| own.hear_key(event, window, cx));
            if is_heard.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        let place = spot(from);
        let places = self.places.borrow();
        let mut rows = places.rows.iter();
        let row = rows.find(|(_, row)| row.iter().any(|(subject, _)| *subject == tab.subject));
        let row = row.map(|(pane, _)| pane.clone());
        let row = row.filter(|pane| scrolled(&self.scrolls, pane).is_some_and(|row| row.most > 0.));
        drop(places);
        self.held = Some(TabGrab {
            tab: tab.clone(),
            from,
            window: window.viewport_size(),
            by: By::Keys {
                at: (place.left, place.top),
                row,
                _keys,
            },
        });
        cx.notify();
        true
    }

    fn is_held_by_keys(&self) -> bool {
        self.held.as_ref().is_some_and(TabGrab::is_by_keys)
    }

    fn place_of(&self, tab: &Tab) -> Option<Bounds<Pixels>> {
        let places = self.places.borrow();
        let mut all = places.rows.values().flatten();
        let (_, spot) = all.find(|(subject, _)| *subject == tab.subject)?;
        Some(Bounds {
            origin: point(px(spot.left as f32), px(spot.top as f32)),
            size: size(px(spot.width as f32), px(spot.height as f32)),
        })
    }

    /// A key while the keyboard holds a tab. True if nothing else gets it.
    fn hear_key(
        &mut self,
        event: &KeystrokeEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // As in Paseo, a terminal keeps its keys.
        if event.context_stack.iter().any(|own| own.contains(TERMINAL)) {
            return false;
        }
        let arrow = match event.keystroke.key.as_str() {
            "left" => Arrow::Left,
            "right" => Arrow::Right,
            "up" => Arrow::Up,
            "down" => Arrow::Down,
            "escape" => {
                self.leave_tab(cx);
                return true;
            }
            // As in Paseo, they press the button that has the focus, also the tab itself, and it stays
            // in the air. Only Tab lets it go from there.
            "space" | "enter" if control::has_focus(window, cx) => return false,
            "space" | "enter" | "tab" => {
                self.drop_held(window, cx);
                return true;
            }
            _ => return false,
        };
        self.step_tab(arrow, window, cx);
        true
    }

    fn step_tab(&mut self, arrow: Arrow, window: &Window, cx: &mut Context<Self>) {
        let Some(shown) = self.shown_spot(window, cx) else {
            return;
        };
        let rows = Rc::clone(&self.scrolls);
        let scrolled = |pane: &PaneId| scrolled(&rows, pane);
        let Some(TabGrab {
            tab,
            by: By::Keys { at, row, .. },
            ..
        }) = &mut self.held
        else {
            return;
        };
        let places = self.places.borrow();
        if let Some(step) = places.step(&tab.subject, arrow, shown, row.clone(), scrolled) {
            *at = step.to;
            *row = step.row;
            if let Some((pane, by)) = step.scrolls
                && let Some(row) = rows.borrow().get(&pane)
            {
                row.set_offset(point(px(-by as f32), row.offset().y));
            }
            cx.notify();
        }
    }

    /// Everything stays as it was if the window has another size.
    pub(crate) fn leave_in_other_size(&mut self, window: &Window) {
        let size = window.viewport_size();
        self.held.take_if(|held| held.window != size);
    }

    /// The tab that the user drags now.
    pub(crate) fn dragged_tab(&self) -> Option<&Subject> {
        let held = self.held.as_ref()?;
        held.moved().map(|_| &held.tab.subject)
    }

    pub(crate) fn follow_tab(
        &mut self,
        to: Point<Pixels>,
        is_pressed: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(TabGrab {
            by: By::Mouse { pressed, way },
            ..
        }) = &mut self.held
        else {
            return;
        };
        if !is_pressed {
            return self.leave_tab(cx);
        }
        if let Some(way) = way {
            way.went.0 |= to.x < way.pointer.x;
            way.went.1 |= to.x > way.pointer.x;
            way.pointer = to;
        } else if (to - *pressed).magnitude() > STARTS {
            let own = cx.weak_entity();
            *way = Some(Way {
                pointer: to,
                went: (to.x < pressed.x, to.x > pressed.x),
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

    /// The mouse came up.
    pub(crate) fn drop_tab(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.is_held_by_keys() {
            self.drop_held(window, cx);
        }
    }

    fn drop_held(&mut self, window: &Window, cx: &mut Context<Self>) {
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
        let shown = self.shown_spot(window, cx)?;
        let pointer = match &held.by {
            By::Mouse { way, .. } => Some(way.as_ref()?.pointer),
            By::Keys { .. } => None,
        };
        // What is beside the panes takes no tabs.
        if pointer.is_some_and(|pointer| pointer.x > self.area.get().right()) {
            return None;
        }
        let pointer = pointer.map(|pointer| (pointer.x.into(), pointer.y.into()));
        let places = self.places.borrow();
        places.drop_of(&held.tab.subject, pointer, shown)
    }

    /// Where the picture of the dragged tab is.
    fn shown_spot(&self, window: &Window, cx: &Context<Self>) -> Option<Spot> {
        let held = self.held.as_ref()?;
        let line = line_height(cx.theme().font_sizes.base, window);
        let place = spot(Bounds {
            origin: held.from.origin + held.moved()?,
            size: size(held.from.size.width.min(WIDEST), line + AROUND),
        });
        Some(match held.by {
            By::Keys {
                at: (left, top), ..
            } => Spot { left, top, ..place },
            By::Mouse { .. } => place,
        })
    }

    /// Lets time pass. A row scrolls while the user holds a tab at one of its ends.
    pub(crate) fn scroll_row(&mut self, window: &Window, cx: &Context<Self>) {
        let now = cx.background_executor().now();
        let Some(way) = self.held.as_mut().and_then(TabGrab::way) else {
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
        // A browser moves it by whole points.
        let moved = held.moved()?.map(|by| (by + px(0.5)).floor());
        let theme = cx.theme();
        let colors = &theme.colors;
        let base = theme.font_sizes.base;
        let group = SharedString::from(names::DRAGGED_TAB.as_str().to_owned());
        let backdrop = Backdrop::of_panel(group);
        let picture = picture_of(&held.tab, colors.foreground, &backdrop, theme);
        let title = held.tab.title.as_deref().map(one_line);
        let place = held.from.origin + moved - self.area.get().origin;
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
