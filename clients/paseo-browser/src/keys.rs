//! Keys that belong to the tab and not to its page.

use paseo_browser_link::{Edit, Held};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageKey {
    /// The keyboard goes to the address.
    Address,
    /// Stops the page if it still loads.
    Reload,
    /// Also what Chromium kept of the page comes anew.
    ReloadAll,
}

impl PageKey {
    /// `is_mac` decides whether Command or Ctrl counts. With both of them, a key is the page's.
    pub fn of(key: &str, held: Held, is_mac: bool) -> Option<Self> {
        let is_ours = if is_mac {
            held.platform && !held.control
        } else {
            held.control && !held.platform
        };
        if !is_ours || held.alt {
            return None;
        }
        match (key.to_lowercase().as_str(), held.shift) {
            ("l", false) => Some(Self::Address),
            ("r", false) => Some(Self::Reload),
            ("r", true) => Some(Self::ReloadAll),
            _ => None,
        }
    }
}

/// What a key does with the text of a page that has no use for it. On a Mac the app has to know, because Chromium
/// leaves these to the menu of the app.
pub fn edit_of(key: &str, held: Held, is_mac: bool) -> Option<Edit> {
    if !is_mac || !held.platform || held.control || held.alt {
        return None;
    }
    match (key.to_lowercase().as_str(), held.shift) {
        ("z", false) => Some(Edit::Undo),
        ("z", true) => Some(Edit::Redo),
        ("x", false) => Some(Edit::Cut),
        ("c", false) => Some(Edit::Copy),
        ("v", false) => Some(Edit::Paste),
        ("a", false) => Some(Edit::SelectAll),
        _ => None,
    }
}

/// Whether Chromium pastes for this key. On a Mac it uses the clipboard of the system itself.
pub fn pastes(key: &str, held: Held) -> bool {
    match key.to_lowercase().as_str() {
        "v" => held.control && !held.alt && !held.platform,
        "insert" => held.shift && !held.control && !held.alt && !held.platform,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_of_the_system_counts_alone() {
        let control = Held {
            control: true,
            ..Held::default()
        };
        let command = Held {
            platform: true,
            ..Held::default()
        };
        let both = Held {
            control: true,
            platform: true,
            ..Held::default()
        };
        assert_eq!(PageKey::of("l", control, false), Some(PageKey::Address));
        assert_eq!(PageKey::of("l", control, true), None);
        assert_eq!(
            PageKey::of(
                "R",
                Held {
                    shift: true,
                    ..command
                },
                true
            ),
            Some(PageKey::ReloadAll)
        );
        assert_eq!(PageKey::of("r", both, false), None);
        assert_eq!(
            PageKey::of(
                "l",
                Held {
                    shift: true,
                    ..control
                },
                false
            ),
            None
        );
        assert_eq!(
            PageKey::of(
                "r",
                Held {
                    alt: true,
                    ..control
                },
                false
            ),
            None
        );
    }

    #[test]
    fn only_a_mac_needs_help_with_text() {
        let held = |shift| Held {
            platform: true,
            shift,
            ..Held::default()
        };
        assert_eq!(edit_of("v", held(false), true), Some(Edit::Paste));
        assert_eq!(edit_of("Z", held(true), true), Some(Edit::Redo));
        assert_eq!(edit_of("v", held(true), true), None);
        assert_eq!(edit_of("v", held(false), false), None);
    }
}
