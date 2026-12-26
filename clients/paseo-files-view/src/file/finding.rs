//! The bar to find and replace, over the text of a file.

use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, KeyDownEvent, Pixels, Subscription, Window, div, px};
use paseo_files::Reader;
use paseo_ui::content::{Chosen, Covered, Source};
use paseo_ui::find_bar::{FindBar, FindEvent, is_find};
use paseo_ui::overlay;
use paseo_ui::shortcut::Keyboard;

use super::{Body, FileView, Text};
use crate::names;

/// Between the bar and the edges of the page.
const AROUND: Pixels = px(8.);

/// The corner in which the bar is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Corner {
    Top,
    Bottom,
}

pub(super) struct Finding {
    bar: Entity<FindBar>,
    corner: Corner,
    _heard: Subscription,
}

impl FileView {
    /// Opens the bar to find a text, or goes to it. Tells whether the file has one now.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(source) = self.searchable() else {
            return false;
        };
        if self.finding.is_none() {
            source.update(cx, Source::open_finding);
            let can_replace = self.editing.is_some();
            let bar = cx.new(|cx| {
                let bar = FindBar::new(names::FILE_FIND, window, cx);
                if can_replace {
                    bar.replacing(window, cx)
                } else {
                    bar
                }
            });
            let query = source.read(cx).query();
            let (text, replacement) = (query.search().to_owned(), query.replacement().to_owned());
            let found = source.read(cx).found();
            bar.update(cx, |bar, cx| {
                bar.set_texts(&text, &replacement, window, cx);
                bar.show(found, cx);
            });
            self.finding = Some(Finding {
                _heard: cx.subscribe_in(&bar, window, Self::hear_find_bar),
                corner: Corner::Top,
                bar,
            });
            cx.notify();
        }
        if let Some(finding) = &self.finding {
            finding.bar.update(cx, |bar, cx| bar.focus(window, cx));
        }
        true
    }

    /// Whether [`find`](Self::find) opens the bar now.
    pub fn can_find(&self) -> bool {
        self.searchable().is_some()
    }

    /// The source that is seen, if its text can be searched. In the original, that is so in a browser.
    pub(super) fn searchable(&self) -> Option<Entity<Source>> {
        let Body::Text(Text {
            source: Some((source, _)),
            ..
        }) = &self.body
        else {
            return None;
        };
        let is_seen = self.reader == Reader::Computer && !self.shows_preview();
        is_seen.then(|| source.clone())
    }

    fn hear_find_bar(
        &mut self,
        bar: &Entity<FindBar>,
        event: &FindEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.searchable() else {
            return;
        };
        match event {
            FindEvent::Changed => {
                let text = bar.read(cx).text(cx).to_owned();
                source.update(cx, |source, cx| source.look_for(&text, cx));
            }
            FindEvent::ReplacementChanged => {
                let text = bar.read(cx).replacement(cx).to_owned();
                source.update(cx, |source, _| source.replace_with(&text));
            }
            FindEvent::Next => source.update(cx, Source::find_next),
            FindEvent::Previous => source.update(cx, Source::find_previous),
            FindEvent::Replace => source.update(cx, Source::replace_next),
            FindEvent::ReplaceAll => source.update(cx, Source::replace_all),
            FindEvent::Close => {
                self.stop_finding(cx);
                source.read(cx).focus().clone().focus(window, cx);
            }
        }
    }

    pub(super) fn stop_finding(&mut self, cx: &mut Context<Self>) {
        if self.finding.take().is_none() {
            return;
        }
        if let Body::Text(Text {
            source: Some((source, _)),
            ..
        }) = &self.body
        {
            source.update(cx, Source::close_finding);
        }
        cx.notify();
    }

    /// The editor says how many matches there are.
    pub(super) fn show_found(&self, source: &Entity<Source>, cx: &mut Context<Self>) {
        if let Some(finding) = &self.finding {
            let found = source.read(cx).found();
            finding.bar.update(cx, |bar, cx| bar.show(found, cx));
        }
    }

    pub(super) fn hear_find_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_wanted = is_find(&event.keystroke, Keyboard::of(cx)) && !overlay::is_open(cx);
        if is_wanted && self.find(window, cx) {
            cx.stop_propagation();
        }
    }

    pub(super) fn find_bar(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let finding = self.finding.as_ref()?;
        let view = cx.weak_entity();
        let place = div()
            .absolute()
            .left(AROUND)
            .right(AROUND)
            .flex()
            .justify_end();
        let place = match finding.corner {
            Corner::Top => place.top(AROUND),
            Corner::Bottom => place.bottom(AROUND),
        };
        let bar = div()
            .max_w_full()
            .on_children_prepainted(move |bars, window, cx| {
                let Some(bar) = bars.first().copied() else {
                    return;
                };
                let view = view.clone();
                // While it is drawn, nobody hears that something has changed.
                window.defer(cx, move |_, cx| {
                    // It may be closed by then.
                    let _ = view.update(cx, |view, cx| view.place_find_bar(bar, cx));
                });
            })
            .child(finding.bar.clone());
        Some(place.child(bar))
    }

    /// Goes to the other corner if the match is behind the bar, and the page can't be scrolled any further.
    fn place_find_bar(&mut self, bar: Bounds<Pixels>, cx: &mut Context<Self>) {
        let Some(source) = self.searchable() else {
            return;
        };
        let Some(finding) = &mut self.finding else {
            return;
        };
        let page = source.read(cx).bounds();
        let covered = match finding.corner {
            Corner::Top => bar.bottom() - page.top(),
            Corner::Bottom => page.bottom() - bar.top(),
        };
        let covered = f64::from(covered.max(px(0.)));
        source.update(cx, |source, _| {
            source.cover(match finding.corner {
                Corner::Top => Covered {
                    top: covered,
                    bottom: 0.,
                },
                Corner::Bottom => Covered {
                    top: 0.,
                    bottom: covered,
                },
            });
        });
        let Some(chosen) = source.read(cx).chosen_place() else {
            return;
        };
        let room = (f64::from(page.size.height), covered);
        let left = f64::from(bar.left() - page.left());
        let corner = finding.corner.beside(chosen, left, room);
        if finding.corner != corner {
            finding.corner = corner;
            cx.notify();
        }
    }
}

impl Corner {
    /// Where the bar goes, so that it is not over what was found.
    fn beside(self, chosen: Chosen, left: f64, (height, covered): (f64, f64)) -> Self {
        let hides = |corner| {
            chosen.right > left
                && match corner {
                    Self::Top => chosen.top < covered && chosen.bottom > 0.,
                    Self::Bottom => chosen.bottom > height - covered && chosen.top < height,
                }
        };
        let other = match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
        };
        if hides(self) && !hides(other) {
            other
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_goes_away_from_a_match() {
        let at = |top, right| Chosen {
            top,
            bottom: top + 14.,
            right,
        };
        let room = (500., 50.);
        let beside = |corner: Corner, chosen| corner.beside(chosen, 200., room);
        assert_eq!(beside(Corner::Top, at(20., 300.)), Corner::Bottom);
        // It's to the left of it, or below, or out of sight.
        assert_eq!(beside(Corner::Top, at(20., 200.)), Corner::Top);
        assert_eq!(beside(Corner::Top, at(50., 300.)), Corner::Top);
        assert_eq!(beside(Corner::Top, at(-20., 300.)), Corner::Top);
        // It doesn't go back on its own.
        assert_eq!(beside(Corner::Bottom, at(20., 300.)), Corner::Bottom);
        assert_eq!(beside(Corner::Bottom, at(470., 300.)), Corner::Top);
        let low = (60., 50.);
        let chosen = Corner::Top.beside(at(20., 300.), 200., low);
        assert_eq!(chosen, Corner::Top);
    }
}
