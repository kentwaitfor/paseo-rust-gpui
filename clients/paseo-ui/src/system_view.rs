//! A view of the system in the window, such as a web page.
//!
//! The system draws it over everything that GPUI draws. So what floats over it tells where it is with
//! [`cover`], and what darkens it with [`shade`]. The view leaves that out of its own area.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Bounds, Global, Pixels, Window, canvas, point, px};

use crate::names::Name;
use crate::overlay;

/// What each system does for its own kind of view.
pub trait SystemView {
    /// It is only called when something changed.
    fn place(&self, place: &Place);

    /// Its page goes on, but nobody sees it.
    fn hide(&self);
}

/// Where a view is, and what is over it.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub bounds: Bounds<Pixels>,
    /// The part of it that is not cut off.
    pub visible: Bounds<Pixels>,
    /// What GPUI draws there has to be seen in its place. None of them lies over another one.
    pub covers: Vec<Cover>,
    /// How much black is over it, from 0 to 1.
    pub shade: f32,
    /// If not, what somebody does there is for GPUI.
    pub takes_input: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cover {
    pub bounds: Bounds<Pixels>,
    pub radius: Pixels,
}

/// What the views need to know about the frame that is drawn now.
#[derive(Default)]
struct Stage {
    views: Vec<(Rc<Shown>, Bounds<Pixels>, Bounds<Pixels>)>,
    covers: Vec<Cover>,
    shade: f32,
    is_waiting: bool,
}

impl Global for Stage {}

/// A view that is in the window. It hides when it is not drawn any more.
struct Shown {
    view: Rc<dyn SystemView>,
    last: RefCell<Option<Place>>,
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.view.hide();
    }
}

/// The stage of this frame. The views are placed after it, when all is known.
fn stage(cx: &mut App) -> &mut Stage {
    if !cx.default_global::<Stage>().is_waiting {
        cx.global_mut::<Stage>().is_waiting = true;
        cx.defer(place_all);
    }
    cx.global_mut()
}

fn place_all(cx: &mut App) {
    let stage = std::mem::take(cx.global_mut::<Stage>());
    let takes_input = !overlay::is_open(cx);
    for (shown, bounds, visible) in stage.views {
        let near = stage.covers.iter();
        let near = near.filter(|cover| cover.bounds.intersects(&visible));
        let place = Place {
            bounds,
            visible,
            covers: apart(near.copied()),
            shade: stage.shade,
            takes_input,
        };
        let mut last = shown.last.borrow_mut();
        if last.as_ref() != Some(&place) {
            shown.view.place(&place);
            *last = Some(place);
        }
    }
}

/// The same area in parts that don't overlap, because a shape with holes can't have one in another.
fn apart(covers: impl Iterator<Item = Cover>) -> Vec<Cover> {
    let mut all: Vec<Cover> = Vec::new();
    for cover in covers {
        let mut parts = vec![cover];
        for other in &all {
            parts = parts.iter().flat_map(|part| without(part, other)).collect();
        }
        all.extend(parts);
    }
    all
}

/// What is left of a cover outside another one.
fn without(cover: &Cover, other: &Cover) -> Vec<Cover> {
    let (own, taken) = (cover.bounds, cover.bounds.intersect(&other.bounds));
    if taken.is_empty() {
        return vec![*cover];
    }
    let part = |left, top, right, bottom| Cover {
        bounds: Bounds::from_corners(point(left, top), point(right, bottom)),
        radius: px(0.),
    };
    let parts = [
        part(own.left(), own.top(), own.right(), taken.top()),
        part(own.left(), taken.top(), taken.left(), taken.bottom()),
        part(taken.right(), taken.top(), own.right(), taken.bottom()),
        part(own.left(), taken.bottom(), own.right(), own.bottom()),
    ];
    let has_area = |part: &Cover| !part.bounds.is_empty();
    parts.into_iter().filter(has_area).collect()
}

/// Shows a view of the system in the place of this element, which fills its parent.
pub fn system_view(name: Name, view: Rc<dyn SystemView>) -> impl IntoElement {
    let measure = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let visible = window.content_mask().bounds.intersect(&bounds);
        let shown = window.with_global_id(name.shared().into(), |id, window| {
            window.with_element_state(id, |shown: Option<Rc<Shown>>, _| {
                let shown = shown.filter(|shown| Rc::ptr_eq(&shown.view, &view));
                let shown = shown.unwrap_or_else(|| {
                    Rc::new(Shown {
                        view,
                        last: RefCell::default(),
                    })
                });
                (shown.clone(), shown)
            })
        });
        stage(cx).views.push((shown, bounds, visible));
    };
    canvas(measure, |_, (), _, _| ()).size_full()
}

/// For what floats: it is seen, and not a view of the system below it.
pub(crate) fn cover(bounds: Bounds<Pixels>, radius: Pixels, cx: &mut App) {
    stage(cx).covers.push(Cover { bounds, radius });
}

/// For what makes everything below it darker, by a part from 0 to 1.
pub(crate) fn shade(part: f32, cx: &mut App) {
    let stage = stage(cx);
    stage.shade = 1. - (1. - stage.shade) * (1. - part);
}

/// For what floats, as a child of it: it is seen, and not a view of the system below it.
pub fn covers(radius: Pixels) -> impl IntoElement {
    let measure = move |bounds, _: &mut Window, cx: &mut App| cover(bounds, radius, cx);
    canvas(measure, |_, (), _, _| ())
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

/// For what makes everything below it darker, by a part from 0 to 1. A child of it.
pub fn shades(part: f32) -> impl IntoElement {
    canvas(move |_, _, cx| shade(part, cx), |_, (), _, _| ()).absolute()
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    fn cover(x: f32, y: f32, width: f32, height: f32) -> Cover {
        Cover {
            bounds: Bounds::new(point(px(x), px(y)), size(px(width), px(height))),
            radius: px(8.),
        }
    }

    #[test]
    fn what_floats_over_something_that_floats_counts_once() {
        let alone = [cover(0., 0., 10., 10.), cover(20., 0., 10., 10.)];
        assert_eq!(apart(alone.into_iter()), alone);
        let inside = [cover(0., 0., 10., 10.), cover(2., 2., 4., 4.)];
        assert_eq!(apart(inside.into_iter()), inside[..1]);

        let all = [
            cover(0., 0., 10., 10.),
            cover(5., 5., 10., 10.),
            cover(-3., 4., 30., 2.),
        ];
        let parts = apart(all.into_iter());
        let holds = |covers: &[Cover], at| {
            let holds = |cover: &&Cover| cover.bounds.contains(&at);
            covers.iter().filter(holds).count()
        };
        for x in -5..30 {
            for y in -5..20 {
                let at = point(px(x as f32 + 0.5), px(y as f32 + 0.5));
                assert_eq!(holds(&parts, at), holds(&all, at).min(1), "{at:?}");
            }
        }
    }
}
