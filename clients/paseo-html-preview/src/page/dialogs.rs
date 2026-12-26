//! What a page asks with `alert`, `confirm` and `prompt`. On phones Paseo shows it, with these words.

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::NSCopying as _;
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UITextField,
    UIViewController,
};
use objc2_web_kit::{WKFrameInfo, WKUIDelegate};

use super::web_kit::WebKit;
use super::web_view::WKWebView;

define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    pub(super) struct Dialogs;

    // SAFETY: The protocol has no rules of its own.
    unsafe impl NSObjectProtocol for Dialogs {}

    // SAFETY: All methods of the protocol are optional.
    unsafe impl WKUIDelegate for Dialogs {}

    /// The library has these methods of the protocol only for macOS.
    // SAFETY: They have the types of the protocol, and each answers once.
    impl Dialogs {
        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(
            &self,
            view: &WKWebView,
            message: &NSString,
            _: &WKFrameInfo,
            answer: &DynBlock<dyn Fn()>,
        ) {
            let Some(top) = top(view) else {
                return answer.call(());
            };
            let dialog = dialog(message, self.mtm());
            let answer = answer.copy();
            button(&dialog, "Ok", UIAlertActionStyle::Default, move || {
                answer.call(());
            });
            top.presentViewController_animated_completion(&dialog, true, None);
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(
            &self,
            view: &WKWebView,
            message: &NSString,
            _: &WKFrameInfo,
            answer: &DynBlock<dyn Fn(Bool)>,
        ) {
            let Some(top) = top(view) else {
                return answer.call((Bool::NO,));
            };
            let dialog = dialog(message, self.mtm());
            let (yes, no) = (answer.copy(), answer.copy());
            button(&dialog, "Ok", UIAlertActionStyle::Default, move || {
                yes.call((Bool::YES,));
            });
            button(&dialog, "Cancel", UIAlertActionStyle::Cancel, move || {
                no.call((Bool::NO,));
            });
            top.presentViewController_animated_completion(&dialog, true, None);
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn prompt(
            &self,
            view: &WKWebView,
            message: &NSString,
            text: Option<&NSString>,
            _: &WKFrameInfo,
            answer: &DynBlock<dyn Fn(*mut NSString)>,
        ) {
            let Some(top) = top(view) else {
                return answer.call((std::ptr::null_mut(),));
            };
            let dialog = dialog(message, self.mtm());
            let text = text.map(|text| text.copy());
            let fill = RcBlock::new(move |field: std::ptr::NonNull<UITextField>| {
                // SAFETY: The system gives a field that lives during this call.
                unsafe { field.as_ref() }.setText(text.as_deref());
            });
            dialog.addTextFieldWithConfigurationHandler(Some(&fill));
            let field = dialog.textFields().and_then(|fields| fields.lastObject());
            let (typed, nothing) = (answer.copy(), answer.copy());
            let ok = button(&dialog, "Ok", UIAlertActionStyle::Default, move || {
                let text = field.as_ref().and_then(|field| field.text());
                let text = text.as_deref().map_or(std::ptr::null(), std::ptr::from_ref);
                typed.call((text.cast_mut(),));
            });
            button(&dialog, "Cancel", UIAlertActionStyle::Cancel, move || {
                nothing.call((std::ptr::null_mut(),));
            });
            dialog.setPreferredAction(Some(&ok));
            top.presentViewController_animated_completion(&dialog, true, None);
        }
    }
);

impl Dialogs {
    /// The web view doesn't keep them.
    pub(super) fn of(web: &WebKit, main: MainThreadMarker) -> Retained<Self> {
        let own = Self::alloc(main).set_ivars(());
        // SAFETY: It is NSObject's own `init`.
        let own: Retained<Self> = unsafe { msg_send![super(own), init] };
        // SAFETY: The view holds it weakly.
        unsafe {
            web.view()
                .setUIDelegate(Some(ProtocolObject::from_ref(&*own)));
        }
        own
    }
}

/// What is in front in the window.
fn top(view: &WKWebView) -> Option<Retained<UIViewController>> {
    let mut top = view.window()?.rootViewController()?;
    while let Some(next) = top.presentedViewController() {
        top = next;
    }
    Some(top)
}

fn dialog(message: &NSString, main: MainThreadMarker) -> Retained<UIAlertController> {
    UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&NSString::new()),
        Some(message),
        UIAlertControllerStyle::Alert,
        main,
    )
}

fn button(
    dialog: &UIAlertController,
    title: &str,
    style: UIAlertActionStyle,
    press: impl Fn() + 'static,
) -> Retained<UIAlertAction> {
    let press = RcBlock::new(move |_: std::ptr::NonNull<UIAlertAction>| press());
    let title = NSString::from_str(title);
    let action = UIAlertAction::actionWithTitle_style_handler(
        Some(&title),
        style,
        Some(&press),
        dialog.mtm(),
    );
    dialog.addAction(&action);
    action
}
