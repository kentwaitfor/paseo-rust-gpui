//! Apple's web view, with what Paseo allows a page. The app uses it on iOS. Its tests run on macOS, where
//! it needs no simulator.

use std::cell::RefCell;

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString, NSURL};
#[cfg(target_os = "macos")]
use objc2_web_kit::WKWebView;
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKWebViewConfiguration,
    WKWebsiteDataStore,
};

#[cfg(target_os = "ios")]
use super::web_view::WKWebView;
use crate::{Document, Guard};

/// It leads nowhere, and links within the page stay in it.
const BASE: &str = "about:blank";

define_class!(
    /// Is asked before the page goes anywhere.
    // SAFETY: NSObject has no rules for its subclasses, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Guard>]
    struct Warden;

    // SAFETY: The protocol has no rules of its own.
    unsafe impl NSObjectProtocol for Warden {}

    // SAFETY: All methods of the protocol are optional.
    unsafe impl WKNavigationDelegate for Warden {}

    /// The library has this method of the protocol only for macOS.
    // SAFETY: It has the types of the protocol, and it always answers once.
    impl Warden {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            answer: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            // SAFETY: It only reads.
            let address = unsafe { action.request() }.URL();
            let address = address.and_then(|address| address.absoluteString());
            // Without an address nobody knows where it leads.
            let may_go = address
                .is_some_and(|address| self.ivars().borrow_mut().allows(&address.to_string()));
            answer.call((if may_go {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }
    }
);

impl Warden {
    fn new(main: MainThreadMarker) -> Retained<Self> {
        let own = Self::alloc(main).set_ivars(RefCell::default());
        // SAFETY: It is NSObject's own `init`.
        unsafe { msg_send![super(own), init] }
    }
}

/// A web view that keeps nothing, opens no windows and reaches nothing of the app.
///
/// One gap stays: WebKit can connect ahead to a server that a pressed link or a `preconnect` hint names,
/// before anybody is asked. It sends no request there, but the server sees the address of the device, and
/// the page chooses the name that is looked up.
pub struct WebKit {
    view: Retained<WKWebView>,
    /// The view doesn't keep it.
    warden: Retained<Warden>,
}

impl WebKit {
    pub fn new(main: MainThreadMarker) -> Self {
        // SAFETY: These are plain settings, made before the view that copies them.
        let view = unsafe {
            let settings = WKWebViewConfiguration::new(main);
            settings.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main));
            settings
                .preferences()
                .setJavaScriptCanOpenWindowsAutomatically(false);
            WKWebView::initWithFrame_configuration(
                WKWebView::alloc(main),
                Default::default(),
                &settings,
            )
        };
        let warden = Warden::new(main);
        // SAFETY: The view holds it weakly, and `Drop` takes it away before it goes.
        unsafe { view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*warden))) };
        Self { view, warden }
    }

    pub fn view(&self) -> &WKWebView {
        &self.view
    }

    pub fn load(&self, document: &Document) {
        self.warden.ivars().borrow_mut().expect();
        let (text, base) = (
            NSString::from_str(document.text()),
            NSURL::URLWithString(&NSString::from_str(BASE)),
        );
        // SAFETY: It copies both.
        unsafe { self.view.loadHTMLString_baseURL(&text, base.as_deref()) };
    }
}

impl Drop for WebKit {
    fn drop(&mut self) {
        // SAFETY: Both are plain requests. A page that is still held somewhere must not go on.
        unsafe {
            self.view.stopLoading();
            self.view.setNavigationDelegate(None);
        }
    }
}
