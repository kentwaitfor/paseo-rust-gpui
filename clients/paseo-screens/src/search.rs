//! Searching in a terminal: the bar over a corner of it, and what the bar says.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, Focusable, Pixels, Size, Subscription, WeakEntity, Window, canvas,
    div,
};
use paseo_terminal::search::{self, Way};
use paseo_ui::find_bar::{FindBar, FindEvent, Found};

use crate::names;
use crate::terminal::{TerminalPane, View};

pub(crate) struct Search {
    view: Entity<View>,
    bar: Entity<FindBar>,
    is_open: bool,
    /// At the bottom, because it would cover what was found.
    is_low: bool,
    /// Of the bar with the space around it.
    size: Size<Pixels>,
    pane: WeakEntity<TerminalPane>,
    _subscriptions: [Subscription; 2],
}

impl Search {
    pub(crate) fn new(
        view: Entity<View>,
        window: &mut Window,
        cx: &mut Context<TerminalPane>,
    ) -> Self {
        let bar = cx.new(|cx| FindBar::new(names::TERMINAL_FIND, window, cx));
        Self {
            is_open: false,
            is_low: false,
            size: Size::default(),
            pane: cx.weak_entity(),
            _subscriptions: [
                cx.subscribe_in(&bar, window, |pane, _, event, window, cx| {
                    if let Some(search) = &mut pane.search {
                        search.hear(*event, window, cx);
                    }
                }),
                cx.observe(&view, |pane, _, cx| {
                    if let Some(search) = &mut pane.search {
                        search.follow(cx);
                    }
                }),
            ],
            view,
            bar,
        }
    }

    /// The text from the last time is searched again.
    pub(crate) fn open(&mut self, window: &mut Window, cx: &mut Context<TerminalPane>) {
        if !self.is_open {
            self.is_open = true;
            // Without a text, the search would only take the selection away.
            if !self.bar.read(cx).text(cx).is_empty() {
                self.go(Way::Up, cx);
            }
        }
        self.bar.update(cx, |bar, cx| bar.focus(window, cx));
    }

    fn go(&self, way: Way, cx: &mut Context<TerminalPane>) {
        let text = self.bar.read(cx).text(cx).to_owned();
        self.view.update(cx, |view, cx| view.search(&text, way, cx));
    }

    fn hear(&mut self, event: FindEvent, window: &mut Window, cx: &mut Context<TerminalPane>) {
        match event {
            // While the user types, the match stays where it is if it can.
            FindEvent::Changed | FindEvent::Previous => self.go(Way::Up, cx),
            FindEvent::Next => self.go(Way::Down, cx),
            FindEvent::Close => {
                self.is_open = false;
                self.view.update(cx, |view, cx| view.stop_search(cx));
                self.view.focus_handle(cx).focus(window, cx);
                cx.notify();
            }
            // Nothing in a terminal can be replaced.
            FindEvent::ReplacementChanged | FindEvent::Replace | FindEvent::ReplaceAll => {}
        }
    }

    /// Says how many matches there are now.
    fn follow(&mut self, cx: &mut Context<TerminalPane>) {
        let terminal = self.view.read(cx).terminal();
        let (search::Found { chosen, total }, is_low) = (terminal.found(), terminal.has_low_bar());
        let found = match self.bar.read(cx).text(cx).is_empty() {
            true => Found::Unsaid,
            false => Found::Matches {
                chosen,
                total,
                has_more: total >= search::Found::MOST,
            },
        };
        self.bar.update(cx, |bar, cx| bar.show(found, cx));
        if self.is_low != is_low {
            self.is_low = is_low;
            cx.notify();
        }
    }

    fn measured(&mut self, size: Size<Pixels>, cx: &mut Context<TerminalPane>) {
        if self.size != size {
            self.size = size;
            self.view.update(cx, |view, cx| view.set_bar(size, cx));
        }
    }

    pub(crate) fn draw(&self) -> Option<AnyElement> {
        if !self.is_open {
            return None;
        }
        let pane = self.pane.clone();
        let measure = canvas(
            move |bounds, _, cx| {
                // The view is being drawn.
                cx.defer(move |cx| {
                    let _ = pane.update(cx, |pane, cx| {
                        if let Some(search) = &mut pane.search {
                            search.measured(bounds.size, cx);
                        }
                    });
                });
            },
            |_, (), _, _| {},
        );
        let frame = div()
            .relative()
            .max_w_full()
            .p_2()
            .child(measure.absolute().inset_0())
            .child(self.bar.clone());
        let over = div().absolute().left_0().right_0().flex().justify_end();
        let over = if self.is_low {
            over.bottom_0()
        } else {
            over.top_0()
        };
        Some(over.child(frame).into_any_element())
    }
}
