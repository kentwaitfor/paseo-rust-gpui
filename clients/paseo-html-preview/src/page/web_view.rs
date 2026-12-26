//! `WKWebView` for iOS. The library only has the one of macOS.

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{MainThreadOnly, extern_class, extern_methods};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSString, NSURL};
use objc2_ui_kit::{UIResponder, UIScrollView, UIView};
use objc2_web_kit::{WKNavigation, WKNavigationDelegate, WKUIDelegate, WKWebViewConfiguration};

extern_class!(
    // SAFETY: As in Apple's headers.
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    pub struct WKWebView;
);

/// The types are those of Apple's headers.
#[expect(non_snake_case, reason = "they are named as those of the library")]
impl WKWebView {
    extern_methods!(
        #[unsafe(method(initWithFrame:configuration:))]
        #[unsafe(method_family = init)]
        pub unsafe fn initWithFrame_configuration(
            this: Allocated<Self>,
            frame: CGRect,
            configuration: &WKWebViewConfiguration,
        ) -> Retained<Self>;

        #[unsafe(method(setNavigationDelegate:))]
        pub unsafe fn setNavigationDelegate(
            &self,
            delegate: Option<&ProtocolObject<dyn WKNavigationDelegate>>,
        );

        #[unsafe(method(setUIDelegate:))]
        pub unsafe fn setUIDelegate(&self, delegate: Option<&ProtocolObject<dyn WKUIDelegate>>);

        #[unsafe(method(loadHTMLString:baseURL:))]
        pub unsafe fn loadHTMLString_baseURL(
            &self,
            text: &NSString,
            base: Option<&NSURL>,
        ) -> Option<Retained<WKNavigation>>;

        #[unsafe(method(stopLoading))]
        pub unsafe fn stopLoading(&self);

        #[unsafe(method(scrollView))]
        pub unsafe fn scrollView(&self) -> Retained<UIScrollView>;
    );
}
