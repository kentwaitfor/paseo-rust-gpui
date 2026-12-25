//! Measures how long the parts of a frame take.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    Window,
};

/// When the parts of one frame began and ended.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    /// The elements are made and say how they want to lie.
    pub begun: Instant,
    /// The boxes have their places, and now the elements get ready to be drawn.
    pub placed: Instant,
    /// Now they are written down for the graphics card.
    pub painting: Instant,
    pub done: Instant,
    /// The window has handed them to the graphics card. Without one, the processor has drawn them by then.
    pub shown: Instant,
}

pub type Frames = Rc<RefCell<Vec<Frame>>>;

/// Goes around all that a window draws. `begun` is when making its elements began.
pub fn timed(begun: Instant, frames: Frames, content: impl IntoElement) -> Timed {
    Timed {
        frames,
        begun,
        content: content.into_any_element(),
    }
}

pub struct Timed {
    frames: Frames,
    begun: Instant,
    content: AnyElement,
}

impl Element for Timed {
    type RequestLayoutState = ();
    type PrepaintState = (Instant, Instant);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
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
    ) -> (Instant, Instant) {
        let placed = Instant::now();
        self.content.prepaint(window, cx);
        (placed, Instant::now())
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (placed, painting): &mut (Instant, Instant),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.content.paint(window, cx);
        let (begun, placed, painting, done) = (self.begun, *placed, *painting, Instant::now());
        let frames = self.frames.clone();
        // The window shows the frame before it does anything else.
        cx.spawn(async move |_| {
            frames.borrow_mut().push(Frame {
                begun,
                placed,
                painting,
                done,
                shown: Instant::now(),
            });
        })
        .detach();
    }
}
