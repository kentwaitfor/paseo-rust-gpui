//! The system's sheet with what other apps can do with a file.

use std::path::Path;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_ui_kit::{UIActivityViewController, UIApplication, UIViewController};

/// As in the original, nothing happens if there is nowhere to show it.
pub(super) fn share(file: &Path) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let Some(front) = front(main) else {
        return;
    };
    let path = NSString::from_str(&file.to_string_lossy());
    let url: Retained<AnyObject> = NSURL::fileURLWithPath(&path).into_super().into();
    let items = NSArray::from_retained_slice(&[url]);
    // SAFETY: An address of a file is something that can be shared, and this is the main thread.
    let sheet = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            main.alloc(),
            &items,
            None,
        )
    };
    // An iPad has to know where it comes from.
    if let Some(popover) = sheet.popoverPresentationController() {
        popover.setSourceView(front.view().as_deref());
    }
    front.presentViewController_animated_completion(&sheet, true, None);
}

/// What covers everything else.
fn front(main: MainThreadMarker) -> Option<Retained<UIViewController>> {
    // The app has one window.
    #[allow(deprecated)]
    let window = UIApplication::sharedApplication(main).keyWindow()?;
    let mut front = window.rootViewController()?;
    while let Some(over) = front.presentedViewController() {
        front = over;
    }
    Some(front)
}
