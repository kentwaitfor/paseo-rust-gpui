//! Tells the app something.

use std::io;

use cef::CefString;
use paseo_browser_link::{Ask, PageId, PageTell, Tell, send};

use crate::post;

pub fn tell(what: &Tell) {
    if send(&mut io::stdout().lock(), what).is_err() {
        // The app is gone.
        post(Ask::Quit);
    }
}

pub fn tell_of(page: PageId, tell: PageTell) {
    self::tell(&Tell::Page { page, tell });
}

pub fn text(from: Option<&CefString>) -> String {
    from.map(ToString::to_string).unwrap_or_default()
}
