//! Notices of a browser, through its `Notification`.

use std::num::NonZeroUsize;
use std::rc::Rc;

use js_sys::{Promise, Reflect};
use paseo_notifications::{NoticeId, Permission, Shown, System};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Notification, NotificationOptions, NotificationPermission};

use crate::Event;

pub struct Browser {
    /// The address of the app's picture.
    picture: Option<String>,
    tell: Rc<dyn Fn(Event)>,
}

impl Browser {
    pub fn new(picture: Option<String>, tell: impl Fn(Event) + 'static) -> Self {
        Self {
            picture,
            tell: Rc::new(tell),
        }
    }

    fn listen(&self, notice: &Notification, name: &str, event: Event) -> Result<(), JsValue> {
        let tell = self.tell.clone();
        let heard = Closure::<dyn Fn()>::new(move || tell(event.clone()));
        // The browser frees it together with the notice.
        let heard = heard.into_js_value();
        notice.add_event_listener_with_callback(name, heard.unchecked_ref())
    }

    fn try_to_show(&self, id: NoticeId, shown: &Shown) -> Result<(), JsValue> {
        let options = NotificationOptions::new();
        if let Some(body) = &shown.body {
            options.set_body(body);
        }
        if let Some(picture) = &self.picture {
            options.set_icon(picture);
        }
        let notice = Notification::new_with_options(&shown.title, &options)?;
        self.listen(&notice, "click", Event::Clicked(id))?;
        self.listen(&notice, "close", Event::Closed(id))
    }
}

impl System for Browser {
    fn permission(&self) -> Permission {
        // Some browsers have none, and none has it on a page without encryption from another device.
        let has_any = Reflect::has(&js_sys::global(), &"Notification".into());
        if !has_any.unwrap_or_default() {
            return Permission::Unsupported;
        }
        match Notification::permission() {
            NotificationPermission::Granted => Permission::Granted,
            NotificationPermission::Denied => Permission::Denied,
            _ => Permission::Open,
        }
    }

    fn ask(&mut self) {
        let answer = Notification::request_permission();
        let tell = self.tell.clone();
        spawn_local(async move {
            // Old browsers return nothing, and count as a no.
            let answer = match answer {
                Ok(answer) => JsFuture::from(Promise::resolve(&answer)).await,
                Err(error) => Err(error),
            };
            tell(Event::Answered(answer.is_ok_and(|said| said == "granted")));
        });
    }

    fn show(&mut self, id: NoticeId, notice: Shown) {
        // Chrome on Android has `Notification`, but only lets a service worker show one.
        if let Err(error) = self.try_to_show(id, &notice) {
            (self.tell)(Event::Failed(id, format!("{error:?}")));
        }
    }

    fn bring_to_front(&mut self) -> bool {
        if let Some(window) = web_sys::window() {
            // The browser may refuse, which changes nothing about what opens.
            let _ = window.focus();
        }
        true
    }

    fn count(&mut self, _: Option<NonZeroUsize>) {}
}
