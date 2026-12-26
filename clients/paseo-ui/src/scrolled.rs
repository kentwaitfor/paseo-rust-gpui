//! Lets something in a page know what scrolls it, such as rows that people drag beyond its edge.

use std::cell::RefCell;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    ScrollHandle, Window,
};

thread_local! {
    /// What scrolls around the element that finds its place now, the nearest last.
    static AROUND: RefCell<Vec<ScrollHandle>> = const { RefCell::new(Vec::new()) };
}

/// What scrolls around the element that finds its place now.
pub(crate) fn around() -> Option<ScrollHandle> {
    AROUND.with_borrow(|around| around.last().cloned())
}

/// Goes into what `handle` scrolls, around all that is in there.
pub fn scrolled(handle: &ScrollHandle, content: impl IntoElement) -> Scrolled {
    Scrolled {
        handle: handle.clone(),
        content: content.into_any_element(),
    }
}

pub struct Scrolled {
    handle: ScrollHandle,
    content: AnyElement,
}

impl Element for Scrolled {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.content.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        AROUND.with_borrow_mut(|around| around.push(self.handle.clone()));
        self.content.prepaint(window, cx);
        AROUND.with_borrow_mut(Vec::pop);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.content.paint(window, cx);
    }
}
