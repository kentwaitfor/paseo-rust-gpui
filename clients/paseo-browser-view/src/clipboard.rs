//! What is copied between the pages and the other programs.
//!
//! On a Mac, Chromium uses the clipboard of the system itself. Elsewhere it has one of its own, which gets what is on
//! the other one right before somebody pastes. Until then, no page can know of it.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use gpui::{App, ClipboardEntry, ClipboardItem, Image, ImageFormat};
use paseo_browser_link::Copied;

/// Nothing if it is something that a page cannot get.
pub fn read(cx: &App) -> Option<Copied> {
    let item = cx.read_from_clipboard()?;
    let is_png = |entry: &ClipboardEntry| match entry {
        ClipboardEntry::Image(image) if image.format == ImageFormat::Png => {
            Some(BASE64_STANDARD.encode(&image.bytes))
        }
        _ => None,
    };
    let copied = Copied {
        text: item.text(),
        png: item.entries().iter().find_map(is_png),
    };
    (copied != Copied::default()).then_some(copied)
}

/// A picture comes before its text, because most systems take only one of them.
pub fn write(copied: &Copied, cx: &App) {
    let png = copied.png.as_ref();
    let picture = png.and_then(|png| BASE64_STANDARD.decode(png).ok());
    let item = match (picture, &copied.text) {
        (Some(bytes), _) => ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes)),
        (None, Some(text)) => ClipboardItem::new_string(text.clone()),
        (None, None) => return,
    };
    cx.write_to_clipboard(item);
}
