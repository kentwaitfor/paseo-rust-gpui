//! Keys that belong to the tab and not to its page.

use paseo_browser_link::Held;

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
}
