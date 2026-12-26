//! What a page gets to read in place of the file.

/// Scripts and styles in the file work, and nothing comes from elsewhere. No rule keeps a page from
/// going to another address by itself: see [`Guard`](crate::Guard).
const POLICY: &str = "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' blob:; \
    style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; \
    connect-src 'none'; form-action 'none'; base-uri 'none'; frame-src 'none'; object-src 'none'";

/// Many scripts stop when they can't keep anything. This keeps it for them until the page closes.
const STORAGE: &str = include_str!("storage.js");

/// The app for desktops shows no longer addresses, because Electron doesn't.
const LONGEST_ADDRESS: usize = 2 * 1024 * 1024;

/// An HTML file with the policy before everything that is in it. A policy only counts in the head of a
/// page, and only for what comes after it. Nobody has to find the head for that: a second doctype
/// further down means nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document(String);

impl Document {
    pub fn new(html: &str) -> Self {
        let storage = STORAGE.trim_end();
        let html = html.strip_prefix('\u{feff}').unwrap_or(html);
        Self(format!(
            "<!doctype html><meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\
            <script>{storage}</script>{html}"
        ))
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    /// All of it as an address. At any other one, links within the page would lead to the app.
    pub fn address(&self) -> String {
        let mut address = String::from("data:text/html;charset=utf-8,");
        for byte in self.0.bytes() {
            if escapes(byte) {
                const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
                address.push('%');
                address.push(DIGITS[usize::from(byte >> 4)].into());
                address.push(DIGITS[usize::from(byte & 15)].into());
            } else {
                address.push(byte.into());
            }
        }
        address
    }

    /// Whether Paseo's app for desktops says that it is too large.
    pub fn is_too_large_for_desktops(&self) -> bool {
        let length = |byte| if escapes(byte) { 3 } else { 1 };
        let start = "data:text/html;charset=utf-8,".len();
        start + self.0.bytes().map(length).sum::<usize>() > LONGEST_ADDRESS
    }
}

/// As JavaScript does it.
fn escapes(byte: u8) -> bool {
    !byte.is_ascii_alphanumeric() && !b"-_.!~*'()".contains(&byte)
}
