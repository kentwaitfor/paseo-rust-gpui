//! Shows the pictures of a page that the graphics chip of a Mac keeps. GPUI cannot draw them itself, so they are in a
//! view of the system under it, and everything that GPUI draws later covers them.

use std::ptr::NonNull;

use gpui::{App, Hsla, NativeView, Window};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSView;
use objc2_core_foundation::CGRect;
use objc2_quartz_core::{CALayer, CATransaction, kCAGravityTopLeft};
use paseo_browser_surfaces::Surface;

pub struct Layer {
    layer: Retained<CALayer>,
    view: NativeView,
}

impl Layer {
    /// Nothing in a test without a window of the system.
    pub fn new(window: &mut Window, cx: &mut App) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let layer = CALayer::new();
        // While the size changes, the last picture keeps its own.
        // SAFETY: it is a constant of the system.
        layer.setContentsGravity(unsafe { kCAGravityTopLeft });
        layer.setMasksToBounds(true);
        let view = NSView::initWithFrame(NSView::alloc(main), CGRect::ZERO);
        // In this order the view leaves the layer to us.
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        // SAFETY: it is a new `NSView`, and only GPUI places it.
        let view = unsafe { NativeView::new(NonNull::from(&*view).cast(), window, cx) };
        match view {
            Ok(view) => Some(Self { layer, view }),
            Err(error) => {
                eprintln!("The page has no place to show: {error}");
                None
            }
        }
    }

    pub fn view(&self) -> NativeView {
        self.view.clone()
    }

    /// What is there without a picture, and behind one that lets it through.
    pub fn set_ground(&self, color: Hsla, cx: &mut App) {
        self.view.set_background(color, cx);
    }

    pub fn show(&self, surface: Option<&Surface>, scale: f32) {
        let picture = surface.map(|surface| {
            let surface: *const _ = surface.system();
            // SAFETY: a surface is an object of the system like any other, and the layer keeps it.
            unsafe { &*surface.cast::<AnyObject>() }
        });
        CATransaction::begin();
        // Without this, one picture fades into the next.
        CATransaction::setDisableActions(true);
        self.layer.setContentsScale(scale.into());
        // SAFETY: a layer can show a surface.
        unsafe { self.layer.setContents(picture) };
        CATransaction::commit();
    }
}
