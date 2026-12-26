//! What a Mac needs before Chromium starts.

use std::cell::Cell;

use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use cef::library_loader::LibraryLoader;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{ClassType, DefinedClass, define_class, extern_class, msg_send};

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

extern_class!(
    /// Only its name is needed here.
    #[unsafe(super(NSObject))]
    struct NSApplication;
);

define_class!(
    /// Chromium wants to know whether the program is just handling an event.
    // SAFETY: NSApplication may be subclassed, and this adds nothing that has to be dropped.
    #[unsafe(super(NSApplication))]
    #[name = "PaseoBrowserHostApplication"]
    #[ivars = Cell<Bool>]
    struct Application;

    unsafe impl CrAppProtocol for Application {
        #[unsafe(method(isHandlingSendEvent))]
        unsafe fn is_handling_send_event(&self) -> Bool {
            self.ivars().get()
        }
    }

    unsafe impl CrAppControlProtocol for Application {
        #[unsafe(method(setHandlingSendEvent:))]
        unsafe fn set_handling_send_event(&self, handling: Bool) {
            self.ivars().set(handling);
        }
    }

    unsafe impl CefAppProtocol for Application {}

    impl Application {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &AnyObject) {
            let before = self.ivars().replace(Bool::YES);
            // SAFETY: the event is the one that this method got.
            let () = unsafe { msg_send![super(self), sendEvent: event] };
            self.ivars().set(before);
        }
    }
);

/// Load Chromium's library from the app bundle, and make the application object that it asks for. The library stays
/// loaded for as long as the result is kept.
pub fn prepare() -> LibraryLoader {
    let program = std::env::current_exe().expect("the program knows its own file");
    let framework = LibraryLoader::new(&program, false);
    assert!(framework.load(), "Chromium's library does not load");
    // SAFETY: this is the main thread, and nothing has made an application object before. The first call makes one of
    // this class, and AppKit keeps it.
    let _: *mut AnyObject = unsafe { msg_send![Application::class(), sharedApplication] };
    framework
}
