//! The calls to macOS.

use std::num::NonZeroUsize;
use std::time::{SystemTime, UNIX_EPOCH};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, define_class, msg_send};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use paseo_notifications::{NoticeId, Shown};

use super::Tell;
use crate::Event;

/// The notification center. A test has its own one.
pub trait Center {
    fn ask(&self, answered: Box<dyn Fn(bool) + Send + Sync>);
    fn show(&self, id: NoticeId, notice: &Shown, failed: Box<dyn Fn(String) + Send + Sync>);
}

/// Names the notices of one start of the app. macOS keeps notices after the app has ended, and the
/// numbers begin again with each start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Names(String);

impl Names {
    fn new() -> Self {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.unwrap_or_default().as_millis();
        Self::of(&format!("{now}-{}", std::process::id()))
    }

    pub fn of(start: &str) -> Self {
        Self(format!("{start}/"))
    }

    pub fn name(&self, id: NoticeId) -> String {
        format!("{}{}", self.0, id.0)
    }

    /// `None` for a notice of an earlier start.
    pub fn find(&self, name: &str) -> Option<NoticeId> {
        name.strip_prefix(&self.0)?.parse().ok().map(NoticeId)
    }
}

struct Listener {
    names: Names,
    tell: Tell,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "PaseoNoticeListener"]
    #[ivars = Listener]
    struct Delegate;

    // SAFETY: It asks for nothing.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: The two methods have the types of the protocol.
    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// Without it, macOS shows nothing while the app is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notice: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            // SAFETY: A constant of the framework.
            let click = unsafe { UNNotificationDefaultActionIdentifier };
            let name = response.notification().request().identifier();
            let Listener { names, tell } = self.ivars();
            if *response.actionIdentifier() == *click
                && let Some(id) = names.find(&name.to_string())
            {
                tell(Event::Clicked(id));
                // macOS takes a clicked one away.
                tell(Event::Closed(id));
            }
            done.call(());
        }
    }
);

impl Delegate {
    fn new(names: Names, tell: Tell) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Listener { names, tell });
        // SAFETY: The method of NSObject has this type.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct RealCenter {
    center: Retained<UNUserNotificationCenter>,
    names: Names,
    /// The center doesn't keep it.
    _delegate: Retained<Delegate>,
}

impl RealCenter {
    pub fn new(tell: Tell) -> Option<Self> {
        NSBundle::mainBundle().bundleIdentifier()?;
        let names = Names::new();
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let delegate = Delegate::new(names.clone(), tell);
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        Some(Self {
            center,
            names,
            _delegate: delegate,
        })
    }
}

impl Center for RealCenter {
    fn ask(&self, answered: Box<dyn Fn(bool) + Send + Sync>) {
        let answered = RcBlock::new(move |is_granted: Bool, _: *mut NSError| {
            answered(is_granted.as_bool());
        });
        let what = UNAuthorizationOptions::Alert
            | UNAuthorizationOptions::Sound
            | UNAuthorizationOptions::Badge;
        self.center
            .requestAuthorizationWithOptions_completionHandler(what, &answered);
    }

    fn show(&self, id: NoticeId, notice: &Shown, failed: Box<dyn Fn(String) + Send + Sync>) {
        let done = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: macOS gives none or a valid one.
            if let Some(error) = unsafe { error.as_ref() } {
                failed(error.localizedDescription().to_string());
            }
        });
        let request = request(&self.names.name(id), notice);
        self.center
            .addNotificationRequest_withCompletionHandler(&request, Some(&done));
    }
}

/// Without a trigger, macOS shows it at once.
pub fn request(name: &str, notice: &Shown) -> Retained<UNNotificationRequest> {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&notice.title));
    if let Some(body) = &notice.body {
        content.setBody(&NSString::from_str(body));
    }
    if !notice.is_silent {
        content.setSound(Some(&UNNotificationSound::defaultSound()));
    }
    UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(name),
        &content,
        None,
    )
}

pub fn set_number(number: Option<NonZeroUsize>, main: MainThreadMarker) {
    let text = number.map(|number| NSString::from_str(&number.to_string()));
    NSApplication::sharedApplication(main)
        .dockTile()
        .setBadgeLabel(text.as_deref());
}
