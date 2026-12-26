//! Tells the app something.

use std::io;

use cef::{CefString, Image, ImplBinaryValue, ImplImage, base64_encode};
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

/// A picture as a PNG in base64, the sharpest one that there is.
pub fn png(image: &Image) -> Option<String> {
    let png = image.as_png(4., 1, Some(&mut 0), Some(&mut 0))?;
    let mut bytes = vec![0; png.size()];
    png.data(Some(&mut bytes), 0);
    Some(CefString::from(&base64_encode(Some(&bytes))).to_string())
}
