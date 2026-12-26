//! A frame over the canvas.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Pixels};
use paseo_ui::system_view::{Place, SystemView, system_view};
use web_sys::wasm_bindgen::JsCast as _;
use web_sys::{Element, HtmlElement};

use super::Page;
use crate::document::Document;
use crate::view::PREVIEW;

/// Only this. The page then belongs to no address, so it reaches neither the app nor what the browser
/// keeps for it, and it opens no windows.
const SANDBOX: &str = "allow-scripts";

pub(crate) struct Frame {
    /// Cuts the page where something is over it.
    holder: HtmlElement,
    shade: HtmlElement,
    frame: RefCell<Option<Element>>,
}

fn element(tag: &str, style: &str) -> Option<HtmlElement> {
    let document = web_sys::window()?.document()?;
    let element = document.create_element(tag).ok()?;
    element.set_attribute("style", style).ok()?;
    element.dyn_into().ok()
}

impl Frame {
    pub(crate) fn new() -> Option<Self> {
        let holder = element("div", "position:fixed;overflow:hidden;visibility:hidden")?;
        let shade = "position:absolute;inset:0;background:black;pointer-events:none";
        let shade = element("div", shade)?;
        holder.append_child(&shade).ok()?;
        let body = web_sys::window()?.document()?.body()?;
        body.append_child(&holder).ok()?;
        Some(Self {
            holder,
            shade,
            frame: RefCell::new(None),
        })
    }
}

fn set(element: &HtmlElement, styles: &[(&str, &str)]) {
    for (name, value) in styles {
        // It can only fail for a style that is fixed.
        let _ = element.style().set_property(name, value);
    }
}

fn place_at(element: &HtmlElement, bounds: Bounds<Pixels>) {
    let text = |length: Pixels| format!("{}px", f32::from(length));
    let styles = [
        ("left", text(bounds.left())),
        ("top", text(bounds.top())),
        ("width", text(bounds.size.width)),
        ("height", text(bounds.size.height)),
    ];
    set(
        element,
        &styles.each_ref().map(|(name, value)| (*name, &**value)),
    );
}

/// Everything but the covers, for `clip-path`. What is cut out gets no input either.
fn cut(place: &Place) -> String {
    if place.covers.is_empty() {
        return "none".into();
    }
    let visible = place.visible;
    let size = visible.size.map(f32::from);
    let mut path = format!("M0 0H{}V{}H0Z", size.width, size.height);
    for cover in &place.covers {
        let bounds = cover.bounds;
        let (left, top) = (
            f32::from(bounds.left() - visible.left()),
            f32::from(bounds.top() - visible.top()),
        );
        let (wide, high) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let radius = f32::from(cover.radius).min(wide / 2.).min(high / 2.);
        let (across, down) = (wide - 2. * radius, high - 2. * radius);
        let turn = format!("a{radius} {radius} 0 0 1");
        // Writing into a text does not fail.
        let _ = write!(
            path,
            "M{} {top}h{across}{turn} {radius} {radius}v{down}{turn} -{radius} {radius}\
            h-{across}{turn} -{radius} -{radius}v-{down}{turn} {radius} -{radius}z",
            left + radius,
        );
    }
    format!("path(evenodd, \"{path}\")")
}

impl SystemView for Frame {
    fn place(&self, place: &Place) {
        place_at(&self.holder, place.visible);
        let clip = cut(place);
        let input = if place.takes_input { "auto" } else { "none" };
        set(
            &self.holder,
            &[
                ("visibility", "visible"),
                ("clip-path", &clip),
                ("pointer-events", input),
            ],
        );
        set(&self.shade, &[("opacity", &place.shade.to_string())]);
        if let Some(frame) = &*self.frame.borrow()
            && let Some(frame) = frame.dyn_ref()
        {
            let origin = place.bounds.origin - place.visible.origin;
            place_at(frame, Bounds::new(origin, place.bounds.size));
        }
    }

    fn hide(&self) {
        set(&self.holder, &[("visibility", "hidden")]);
    }
}

impl Page for Frame {
    /// Each document gets a new frame. Chromium can leave one empty that goes to another address
    /// while it is hidden.
    fn load(&self, document: &Document) {
        let style = "position:absolute;border:none;background-color:white";
        let Some(frame) = element("iframe", style) else {
            return;
        };
        for (name, value) in [
            ("data-testid", PREVIEW.as_str()),
            ("title", "HTML"),
            ("sandbox", SANDBOX),
            ("referrerpolicy", "no-referrer"),
            // Last, because the others only count for what loads after them.
            ("src", &document.address()),
        ] {
            if frame.set_attribute(name, value).is_err() {
                return;
            }
        }
        let old = self.frame.borrow_mut().take();
        if let Some(old) = old {
            if let Some(style) = old.get_attribute("style") {
                let _ = frame.set_attribute("style", &style);
            }
            old.remove();
        }
        if self.holder.insert_before(&frame, Some(&self.shade)).is_ok() {
            self.frame.replace(Some(frame.into()));
        }
    }

    fn element(self: Rc<Self>) -> AnyElement {
        system_view(PREVIEW, self).into_any_element()
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        self.holder.remove();
    }
}
