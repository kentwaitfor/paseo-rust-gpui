//! Where the keyboard can go in a page: its links, pictures and buttons.

use std::collections::BTreeMap;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AccessibleAction, App, Bounds, Context, Entity, FocusHandle, Hsla, KeyDownEvent, Modifiers,
    MouseButton, Pixels, Point, Role, Stateful, Subscription, Window, div, fill, point, px,
};

use super::blocks::Blocks;
use super::markdown::{Markdown, Press, Pressable};
use super::page::{Area, Page};
use crate::names::Named;

/// The ring around a link or a picture starts here and is as wide.
const RING: f32 = 2.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Goal {
    Press(Pressable),
    /// The button of a block that copies it.
    Copy(usize),
}

#[derive(Debug, Clone)]
pub(crate) struct Stop {
    pub goal: Goal,
    /// One for each line, and for each picture in a link.
    pub parts: Vec<Area>,
    /// In which scrolled part of the page it is.
    pub scrolled: Option<usize>,
    pub said: String,
    /// Which part of the text it starts with.
    leaf: usize,
}

/// All of them, in the order of the text.
pub(crate) fn find(page: &Page, blocks: &Blocks) -> Vec<Stop> {
    let mut links: BTreeMap<usize, Stop> = BTreeMap::new();
    let mut add = |link: usize, leaf, scrolled, area: Area, said: &str| {
        if blocks.links[link].is_inert() {
            return;
        }
        let stop = links.entry(link).or_insert_with(|| Stop {
            goal: Goal::Press(Pressable::Link(link)),
            parts: Vec::new(),
            scrolled,
            said: String::new(),
            leaf,
        });
        match stop.parts.last_mut() {
            Some(last) if last.y == area.y && last.height == area.height => {
                last.width = area.right() - last.x;
            }
            _ => stop.parts.push(area),
        }
        stop.said.push_str(said);
    };
    let mut leaves: Vec<(f32, usize)> = Vec::new();
    for text in page.texts.iter().filter(|text| !text.item.is_marker) {
        let (scrolled, text) = (text.scrolled, &text.item);
        leaves.push((text.y, text.passage.origin(0).leaf));
        for line in &text.lines {
            for (part, look) in text.passage.looks_in(line.range.clone()) {
                if let Some(link) = look.link {
                    let leaf = text.passage.origin(part.start).leaf;
                    // The space at the end of a line is not there.
                    let end = part.end.min(line.text_end).max(part.start);
                    // It is as high as the text around it, whatever is in the link.
                    let area = Area {
                        y: text.y + line.baseline - text.reach.above,
                        height: text.reach.above + text.reach.below,
                        ..text.area(line, part.start, end)
                    };
                    add(link, leaf, scrolled, area, &text.passage.text[part]);
                }
            }
        }
    }
    let mut stops = Vec::new();
    for picture in &page.pictures {
        let (scrolled, picture) = (picture.scrolled, picture.item);
        let figure = &blocks.figures[picture.figure];
        leaves.push((picture.area.y, picture.origin.leaf));
        match figure.link {
            Some(link) => add(
                link,
                picture.origin.leaf,
                scrolled,
                picture.area,
                &figure.description,
            ),
            None => stops.push(Stop {
                goal: Goal::Press(Pressable::Picture(picture.figure)),
                parts: vec![picture.area],
                scrolled,
                said: figure.description.clone(),
                leaf: picture.origin.leaf,
            }),
        }
    }
    // The button of a block is before everything in it.
    let copies = page.buttons.iter().enumerate();
    // An inner one ended first, but starts later.
    let copies = copies.rev().map(|(at, button)| {
        let block = button.block;
        let inside = leaves
            .iter()
            .filter(|(y, _)| (block.y..block.y + block.height).contains(y));
        Stop {
            goal: Goal::Copy(at),
            parts: vec![block],
            scrolled: None,
            said: String::new(),
            leaf: inside.map(|(_, leaf)| *leaf).min().unwrap_or_default(),
        }
    });
    let mut all: Vec<Stop> = copies.collect();
    all.extend(links.into_values());
    all.append(&mut stops);
    all.sort_by_key(|stop| stop.leaf);
    all
}

/// What the keyboard can go to, as long as a text is shown.
#[derive(Default)]
pub(crate) struct Focused {
    handles: BTreeMap<Pressable, (FocusHandle, [Subscription; 2])>,
    /// Where the keyboard is, if it went there and not the mouse.
    ring: Option<Pressable>,
    /// Whether that was not scrolled to yet.
    is_new: bool,
}

impl Markdown {
    pub(crate) fn has_ring(&self, on: Pressable) -> bool {
        self.focused.ring == Some(on)
    }

    /// What the keyboard went to since this was asked last.
    pub(crate) fn take_reached(&mut self) -> Option<Pressable> {
        std::mem::take(&mut self.focused.is_new)
            .then_some(self.focused.ring)
            .flatten()
    }

    fn focus_of(
        &mut self,
        on: Pressable,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FocusHandle {
        let (focus, _) = self.focused.handles.entry(on).or_insert_with(|| {
            let focus = cx.focus_handle().tab_index(0).tab_stop(true);
            // They run while the window draws, when a change would not be noticed.
            let events = [
                cx.on_focus(&focus, window, move |_, window, cx| {
                    cx.defer_in(window, move |markdown, window, cx| {
                        if window.last_input_was_keyboard() {
                            markdown.reach(on, cx);
                        }
                    });
                }),
                cx.on_blur(&focus, window, move |_, window, cx| {
                    cx.defer_in(window, move |markdown, _, cx| markdown.leave(on, cx));
                }),
            ];
            (focus, events)
        });
        focus.clone()
    }

    /// As a click does.
    pub(crate) fn focus(&self, on: Pressable, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((focus, _)) = self.focused.handles.get(&on) {
            window.focus(focus, cx);
        }
    }

    fn reach(&mut self, on: Pressable, cx: &mut Context<Self>) {
        self.focused.ring = Some(on);
        self.focused.is_new = true;
        if let Pressable::Link(link) = on {
            self.show_tooltip(link, Duration::ZERO, cx);
        }
        cx.notify();
    }

    fn leave(&mut self, on: Pressable, cx: &mut Context<Self>) {
        if self.has_ring(on) {
            self.focused.ring = None;
            if let Pressable::Link(link) = on {
                self.hide_tooltip(link, cx);
            }
            cx.notify();
        }
    }

    fn press_with_keyboard(&mut self, on: Pressable, modifiers: Modifiers, cx: &mut Context<Self>) {
        match on {
            Pressable::Link(link) => {
                self.hide_tooltip(link, cx);
                let button = MouseButton::Left;
                self.follow(link, Press::Click { button, modifiers }, cx);
            }
            Pressable::Picture(figure) => self.enlarge(figure, cx),
        }
    }

    /// Something that can't be seen, and that has the focus for a link or a picture. The mouse is heard by the page.
    pub(crate) fn stop(
        markdown: &Entity<Self>,
        on: Pressable,
        stop: &Stop,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<gpui::Div> {
        let focus = markdown.update(cx, |markdown, cx| markdown.focus_of(on, window, cx));
        let (name, role) = match on {
            Pressable::Link(link) => (markdown.read(cx).name("link", link), Role::Link),
            Pressable::Picture(at) => (markdown.read(cx).name("picture", at), Role::Button),
        };
        let first = stop.parts.first().copied().unwrap_or_default();
        let (typed, chosen) = (markdown.clone(), markdown.clone());
        div()
            .named(name)
            .role(role)
            .aria_label(stop.said.clone())
            .w(px(first.width))
            .h(px(first.height))
            .track_focus(&focus)
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                let does = match &*event.keystroke.key {
                    "enter" => true,
                    "space" => matches!(on, Pressable::Picture(_)),
                    _ => false,
                };
                if !does {
                    return;
                }
                cx.stop_propagation();
                if !event.is_held {
                    let modifiers = event.keystroke.modifiers;
                    typed.update(cx, |markdown, cx| {
                        markdown.press_with_keyboard(on, modifiers, cx)
                    });
                }
            })
            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                chosen.update(cx, |markdown, cx| {
                    markdown.press_with_keyboard(on, Modifiers::default(), cx);
                });
            })
    }
}

/// Paints a ring around all parts together, as browsers do for a link that goes over several lines.
pub(crate) fn paint_ring(
    parts: &[Area],
    radius: f32,
    color: Hsla,
    origin: Point<Pixels>,
    window: &mut Window,
) {
    if let ([only], true) = (parts, radius > 0.) {
        let bounds = grown(only, 2. * RING).bounds() + origin;
        let ring = gpui::outline(bounds, color, gpui::BorderStyle::Solid)
            .corner_radii(px(radius + 2. * RING))
            .border_widths(px(RING));
        window.paint_quad(ring);
        return;
    }
    // In whole pixels of the screen, so that lines close to each other have no gap.
    let scale = window.scale_factor();
    let pixels = |points: Pixels| (f32::from(points) * scale).round();
    let parts: Vec<Area> = parts
        .iter()
        .map(|part| {
            let bounds = part.bounds() + origin;
            let (x, y) = (pixels(bounds.left()), pixels(bounds.top()));
            Area {
                x,
                y,
                width: pixels(bounds.right()) - x,
                height: pixels(bounds.bottom()) - y,
            }
        })
        .collect();
    for area in ring_of(&parts, (RING * scale).round()) {
        let bounds = area.bounds().map(|pixels| pixels / scale);
        window.paint_quad(fill(bounds, color));
    }
}

fn grown(area: &Area, by: f32) -> Area {
    Area {
        x: area.x - by,
        y: area.y - by,
        width: area.width + 2. * by,
        height: area.height + 2. * by,
    }
}

/// What is close to one of the areas, but not too close to any.
fn ring_of(parts: &[Area], ring: f32) -> Vec<Area> {
    let outer: Vec<Area> = parts.iter().map(|part| grown(part, 2. * ring)).collect();
    let inner: Vec<Area> = parts.iter().map(|part| grown(part, ring)).collect();
    let sides = |start: fn(&Area) -> f32, length: fn(&Area) -> f32| {
        let mut sides: Vec<f32> = outer
            .iter()
            .chain(&inner)
            .flat_map(|area| [start(area), start(area) + length(area)])
            .collect();
        sides.sort_by(f32::total_cmp);
        sides.dedup();
        sides
    };
    let (xs, ys) = (
        sides(|area| area.x, |area| area.width),
        sides(|area| area.y, |area| area.height),
    );
    let has = |areas: &[Area], x: f32, y: f32| {
        areas.iter().any(|area| {
            (area.x..area.right()).contains(&x) && (area.y..area.y + area.height).contains(&y)
        })
    };
    let mut ring: Vec<Area> = Vec::new();
    for row in ys.windows(2) {
        let (top, bottom) = (row[0], row[1]);
        let start_of_row = ring.len();
        for column in xs.windows(2) {
            let (left, right) = (column[0], column[1]);
            let (x, y) = (left.midpoint(right), top.midpoint(bottom));
            if !has(&outer, x, y) || has(&inner, x, y) {
                continue;
            }
            match ring[start_of_row..].last_mut() {
                Some(last) if last.right() >= left => last.width = right - last.x,
                _ => ring.push(Area {
                    x: left,
                    y: top,
                    width: right - left,
                    height: bottom - top,
                }),
            }
        }
    }
    ring
}

/// How far to scroll sideways so that something can be seen in an area.
pub(crate) fn scroll_to(stop: &Stop, now: f32, area: Area) -> f32 {
    let left = stop
        .parts
        .iter()
        .map(|part| part.x)
        .fold(f32::MAX, f32::min);
    let right = stop.parts.iter().map(Area::right).fold(0., f32::max);
    now.max(right - area.right()).min(left - area.x)
}

/// Where all of it is in the window.
pub(crate) fn bounds_of(stop: &Stop, origin: Point<Pixels>) -> Bounds<Pixels> {
    let parts = stop.parts.iter().map(|part| part.bounds() + origin);
    parts
        .reduce(|all, part| all.union(&part))
        .unwrap_or_else(|| Bounds::new(point(origin.x, origin.y), gpui::Size::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f32, y: f32, width: f32, height: f32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_ring_goes_around_everything_together() {
        let size = |ring: &[Area]| {
            ring.iter()
                .map(|area| area.width * area.height)
                .sum::<f32>()
        };
        let one = ring_of(&[area(10., 10., 20., 10.)], 2.);
        assert_eq!(size(&one), 28. * 18. - 24. * 14.);
        // Two halves have no line between them.
        let halves = [area(10., 10., 10., 10.), area(20., 10., 10., 10.)];
        assert_eq!(size(&ring_of(&halves, 2.)), size(&one));
        let apart = [area(10., 10., 20., 10.), area(100., 30., 20., 10.)];
        assert_eq!(size(&ring_of(&apart, 2.)), 2. * size(&one));
    }
}
