//! A page over what GPUI draws, with holes for what floats over it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Pixels, Point, Window};
use objc2::rc::Retained;
use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_quartz_core::{CAShapeLayer, kCAFillRuleEvenOdd};
use objc2_ui_kit::{
    UIBezierPath, UIColor, UIEvent, UIScrollViewContentInsetAdjustmentBehavior, UIView,
};
use paseo_ui::system_view::{Place, SystemView, system_view};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::Page;
use super::dialogs::Dialogs;
use super::web_kit::WebKit;
use crate::document::Document;
use crate::view::PREVIEW;

/// Where fingers reach the page, from its own corner.
#[derive(Default)]
struct Touch {
    takes_input: Cell<bool>,
    covers: RefCell<Vec<CGRect>>,
}

define_class!(
    /// Cuts the page where something is over it.
    // SAFETY: UIView may have subclasses, and this has no `Drop`.
    #[unsafe(super(UIView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Touch]
    struct Holder;

    impl Holder {
        #[unsafe(method(pointInside:withEvent:))]
        fn is_inside(&self, at: CGPoint, _: Option<&UIEvent>) -> bool {
            let touch = self.ivars();
            touch.takes_input.get()
                && holds(self.bounds(), at)
                && !touch.covers.borrow().iter().any(|cover| holds(*cover, at))
        }
    }
);

fn holds(area: CGRect, at: CGPoint) -> bool {
    let (x, y) = (at.x - area.origin.x, at.y - area.origin.y);
    (0. ..area.size.width).contains(&x) && (0. ..area.size.height).contains(&y)
}

/// As the system measures it, from another point.
fn area(bounds: Bounds<Pixels>, from: Point<Pixels>) -> CGRect {
    let length = |length: Pixels| f64::from(f32::from(length));
    CGRect::new(
        CGPoint::new(
            length(bounds.left() - from.x),
            length(bounds.top() - from.y),
        ),
        CGSize::new(length(bounds.size.width), length(bounds.size.height)),
    )
}

pub(crate) struct Phone {
    main: MainThreadMarker,
    holder: Retained<Holder>,
    shade: Retained<UIView>,
    /// While it is to see. As in Paseo, a hidden page ends and starts anew.
    web: RefCell<Option<(WebKit, Retained<Dialogs>)>>,
    document: RefCell<Option<Document>>,
}

impl Phone {
    pub(crate) fn new(window: &Window) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let RawWindowHandle::UiKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        // SAFETY: GPUI gives its own view, which lives as long as the window that is borrowed here.
        let parent: &UIView = unsafe { handle.ui_view.cast().as_ref() };
        let holder = Holder::alloc(main).set_ivars(Touch::default());
        // SAFETY: It is UIView's own `init`.
        let holder: Retained<Holder> = unsafe { msg_send![super(holder), init] };
        holder.setClipsToBounds(true);
        holder.setHidden(true);
        let shade = UIView::new(main);
        shade.setBackgroundColor(Some(&UIColor::blackColor()));
        shade.setUserInteractionEnabled(false);
        holder.addSubview(&shade);
        parent.addSubview(&holder);
        Some(Self {
            main,
            holder,
            shade,
            web: RefCell::default(),
            document: RefCell::default(),
        })
    }

    fn start(&self, document: &Document) -> (WebKit, Retained<Dialogs>) {
        let web = WebKit::new(self.main);
        let view = web.view();
        // SAFETY: These are plain settings.
        unsafe {
            view.setBackgroundColor(Some(&UIColor::whiteColor()));
            view.scrollView().setContentInsetAdjustmentBehavior(
                UIScrollViewContentInsetAdjustmentBehavior::Never,
            );
        }
        let dialogs = Dialogs::of(&web, self.main);
        self.holder.insertSubview_belowSubview(view, &self.shade);
        web.load(document);
        (web, dialogs)
    }

    fn end(&self) {
        if let Some((web, _)) = self.web.take() {
            web.view().removeFromSuperview();
        }
    }
}

impl SystemView for Phone {
    fn place(&self, place: &Place) {
        let from = place.visible.origin;
        self.holder.setFrame(area(place.visible, Point::default()));
        self.holder.setHidden(false);
        let whole = area(place.visible, from);
        self.shade.setFrame(whole);
        self.shade.setAlpha(f64::from(place.shade));

        let touch = self.holder.ivars();
        touch.takes_input.set(place.takes_input);
        let covers = place.covers.iter();
        let covers = covers.map(|cover| (area(cover.bounds, from), cover.radius));
        let covers: Vec<_> = covers.collect();
        touch
            .covers
            .replace(covers.iter().map(|(cover, _)| *cover).collect());
        let mask = (!covers.is_empty()).then(|| {
            let path = UIBezierPath::bezierPathWithRect(whole);
            for (cover, radius) in covers {
                let radius = f64::from(f32::from(radius));
                path.appendPath(&UIBezierPath::bezierPathWithRoundedRect_cornerRadius(
                    cover, radius,
                ));
            }
            let mask = CAShapeLayer::new();
            mask.setPath(Some(&path.CGPath()));
            // SAFETY: It is a constant of the system.
            mask.setFillRule(unsafe { kCAFillRuleEvenOdd });
            mask
        });
        // SAFETY: The mask is new, so it is in no other layer.
        unsafe {
            self.holder
                .layer()
                .setMask(mask.as_deref().map(|mask| &**mask))
        };

        let mut web = self.web.borrow_mut();
        if web.is_none()
            && let Some(document) = &*self.document.borrow()
        {
            *web = Some(self.start(document));
        }
        if let Some((web, _)) = &*web {
            web.view().setFrame(area(place.bounds, from));
            if !place.takes_input {
                // The keyboard goes with what floats.
                web.view().endEditing(true);
            }
        }
    }

    fn hide(&self) {
        self.holder.setHidden(true);
        self.end();
    }
}

impl Page for Phone {
    fn load(&self, document: &Document) {
        if let Some((web, _)) = &*self.web.borrow() {
            web.load(document);
        }
        self.document.replace(Some(document.clone()));
    }

    fn element(self: Rc<Self>) -> AnyElement {
        system_view(PREVIEW, self).into_any_element()
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        self.end();
        self.holder.removeFromSuperview();
    }
}
