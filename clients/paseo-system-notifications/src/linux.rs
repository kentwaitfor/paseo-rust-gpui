//! Notices on a Linux desktop, whose service for them listens on D-Bus.
//!
//! They look as those that Electron sends for Paseo. It ignores there whether a notice is silent, so
//! the desktop alone decides about the sound.

use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use notify_rust::{Hint, Notification, NotificationResponse, Urgency, get_capabilities};
use paseo_notifications::{NoticeId, Permission, Shown, System};

use crate::Event;

/// How the desktop knows the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    /// The name of its `.desktop` file, without the ending.
    pub desktop_entry: Option<String>,
    pub picture: Option<PathBuf>,
}

pub struct Linux {
    app: App,
    bring_to_front: Box<dyn FnMut() -> bool>,
    tell: Arc<dyn Fn(Event) + Send + Sync>,
}

impl Linux {
    /// `bring_to_front` is as in [`System`]. `tell` gets the events, each on some other thread.
    pub fn new(
        app: App,
        bring_to_front: impl FnMut() -> bool + 'static,
        tell: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        Self {
            app,
            bring_to_front: Box::new(bring_to_front),
            tell: Arc::new(tell),
        }
    }
}

impl System for Linux {
    /// Nobody is asked on Linux.
    fn permission(&self) -> Permission {
        Permission::Granted
    }

    fn ask(&mut self) {}

    fn show(&mut self, id: NoticeId, notice: Shown) {
        let app = self.app.clone();
        let tell = self.tell.clone();
        // The desktop can take its time, and a notice can stay for days.
        let waits = move || {
            if let Err(error) = show(&app, &notice, || tell(Event::Clicked(id))) {
                tell(Event::Failed(id, error.to_string()));
            } else {
                tell(Event::Closed(id));
            }
        };
        let thread = thread::Builder::new().name("notice".into());
        if let Err(error) = thread.spawn(waits) {
            (self.tell)(Event::Failed(id, error.to_string()));
        }
    }

    fn bring_to_front(&mut self) -> bool {
        (self.bring_to_front)()
    }

    fn count(&mut self, _: Option<NonZeroUsize>) {}
}

/// Returns when the notice is gone.
fn show(app: &App, notice: &Shown, clicked: impl FnOnce()) -> notify_rust::error::Result<()> {
    let can = get_capabilities().unwrap_or_default();
    let can = |what: &str| can.iter().any(|one| one == what);
    let mut shown = Notification::new();
    shown
        .appname(&app.name)
        .summary(&notice.title)
        .body(notice.body.as_deref().unwrap_or_default())
        .urgency(Urgency::Normal);
    if can("actions") {
        shown.action("default", "Show");
    }
    // The desktop may put it to those that are there already.
    if let Some(append) = ["append", "x-canonical-append"]
        .into_iter()
        .find(|name| can(name))
    {
        shown.hint(Hint::Custom(append.into(), "true".into()));
    }
    if let Some(entry) = &app.desktop_entry {
        shown.hint(Hint::DesktopEntry(entry.clone()));
    }
    if let Some(picture) = app.picture.as_ref().and_then(|picture| picture.to_str()) {
        shown.hint(Hint::ImagePath(picture.into()));
    }
    if let Ok(process) = std::process::id().try_into() {
        shown.hint(Hint::CustomInt("sender-pid".into(), process));
    }
    shown
        .show()?
        .wait_for_response(|response: &NotificationResponse| {
            if !matches!(response, NotificationResponse::Closed(_)) {
                clicked();
            }
        })
}
