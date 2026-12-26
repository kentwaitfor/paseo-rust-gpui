//! Where a page may go. The systems of phones and Macs ask for each address, browsers don't.

/// What a page wants with an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goes {
    /// To the document that it is given.
    ToStart,
    /// To another place in it.
    Within,
    Away,
}

impl Goes {
    pub fn to(address: &str) -> Self {
        match address {
            "" | "about:blank" | "about:srcdoc" => Self::ToStart,
            _ if address.starts_with("about:blank#") => Self::Within,
            _ if address.starts_with("about:srcdoc#") => Self::Within,
            _ => Self::Away,
        }
    }
}

/// Lets a page load once, and then only move within itself.
#[derive(Debug, Default)]
pub struct Guard {
    has_started: bool,
}

impl Guard {
    /// Before the page is given a document.
    pub const fn expect(&mut self) {
        self.has_started = false;
    }

    pub fn allows(&mut self, address: &str) -> bool {
        match Goes::to(address) {
            Goes::ToStart => !std::mem::replace(&mut self.has_started, true),
            Goes::Within => true,
            Goes::Away => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_loads_once_for_each_document() {
        let mut guard = Guard::default();
        assert!(guard.allows("about:blank"));
        assert!(guard.allows("about:blank#end"));
        assert!(!guard.allows("about:blank"));
        assert!(!guard.allows("https://example.com"));
        guard.expect();
        assert!(!guard.allows("https://example.com"));
        assert!(guard.allows("about:blank"));
    }
}
