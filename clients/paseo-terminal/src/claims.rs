//! Who decides the size and the colors of a terminal that several clients show.
//!
//! The daemon follows one client. Whoever uses the terminal claims it, and from then on only the
//! updates of that client count.

use crate::size::{Resize, Size};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Claim,
    /// Counts only if this client has the claim.
    Update,
}

/// How the terminal is shown at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Presence {
    /// The user can see its workspace, and the app is in front.
    pub shown: bool,
    /// Its pane is the one in use.
    pub focused: bool,
    pub connected: bool,
    /// It has measured how many cells fit.
    pub measured: bool,
}

impl Presence {
    fn may_update(self) -> bool {
        self.shown && self.connected && self.measured
    }

    pub fn may_claim(self) -> bool {
        self.may_update() && self.focused
    }
}

/// The claim of one pane to the size of one terminal.
#[derive(Debug, Default)]
pub struct SizeClaim {
    sent: Option<Size>,
    focus: Focus,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Focus {
    #[default]
    Unclaimed,
    Asked,
    Claimed,
}

impl SizeClaim {
    /// Whether to measure again and claim the size, because the pane came into use.
    pub fn presence_changed(&mut self, presence: Presence) -> bool {
        if !presence.focused {
            self.focus = Focus::Unclaimed;
        } else if self.focus != Focus::Claimed {
            if !presence.may_claim() {
                self.focus = Focus::Unclaimed;
            } else if self.focus == Focus::Unclaimed {
                self.focus = Focus::Asked;
                self.sent = None;
                return true;
            }
        }
        false
    }

    /// The user went into the terminal, so its size has to be claimed again.
    pub fn used(&mut self) {
        self.sent = None;
    }

    /// Whether to tell the daemon this size, and how. Older daemons do not know who has the claim,
    /// so they hear only claims, and only new ones.
    pub fn resized(
        &mut self,
        resize: Resize,
        presence: Presence,
        daemon_knows_owners: bool,
    ) -> Option<Intent> {
        let is_new = self.sent != Some(resize.size);
        let (intent, sends) = if resize.claims {
            let worth_it = daemon_knows_owners || resize.forced || is_new;
            (Intent::Claim, presence.may_claim() && worth_it)
        } else {
            let update = daemon_knows_owners && presence.may_update() && is_new;
            (Intent::Update, update)
        };
        if sends {
            self.sent = Some(resize.size);
        }
        if resize.claims && self.focus == Focus::Asked {
            self.focus = if sends {
                Focus::Claimed
            } else {
                Focus::Unclaimed
            };
        }
        sends.then_some(intent)
    }
}

/// The claim of one pane to the colors that one terminal reports to its programs.
#[derive(Debug)]
pub struct ColorClaim<C> {
    sent: Option<C>,
    claimed: bool,
}

impl<C> Default for ColorClaim<C> {
    fn default() -> Self {
        Self {
            sent: None,
            claimed: false,
        }
    }
}

impl<C: PartialEq> ColorClaim<C> {
    /// Whether to tell the daemon these colors, and how. Call it when anything changed, and with
    /// `used` when the user went into the terminal.
    pub fn sync(
        &mut self,
        colors: C,
        presence: Presence,
        used: bool,
        daemon_knows_owners: bool,
    ) -> Option<Intent> {
        if !daemon_knows_owners || !presence.connected {
            *self = Self::default();
            return None;
        }
        let is_new = self.sent.as_ref() != Some(&colors);
        let intent = if presence.shown && presence.focused {
            if !used && self.claimed && !is_new {
                return None;
            }
            self.claimed = true;
            Intent::Claim
        } else {
            self.claimed = false;
            // The user can change the theme in the settings, where the terminal is not shown.
            if self.sent.is_none() || !is_new {
                return None;
            }
            Intent::Update
        };
        self.sent = Some(colors);
        Some(intent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: Presence = Presence {
        shown: true,
        focused: true,
        connected: true,
        measured: true,
    };
    const BESIDE: Presence = Presence {
        focused: false,
        ..READY
    };
    const OFFLINE: Presence = Presence {
        connected: false,
        ..READY
    };

    fn resize(rows: u32, claims: bool) -> Resize {
        Resize {
            size: Size::new(rows, 80).unwrap(),
            claims,
            forced: false,
        }
    }

    #[test]
    fn a_pane_claims_once_each_time_it_comes_into_use() {
        let mut claim = SizeClaim::default();
        assert!(!claim.presence_changed(OFFLINE));
        assert!(claim.presence_changed(READY));
        assert!(!claim.presence_changed(READY));
        assert_eq!(
            claim.resized(resize(24, true), READY, true),
            Some(Intent::Claim)
        );
        assert!(!claim.presence_changed(READY));
        assert!(!claim.presence_changed(BESIDE));
        assert!(claim.presence_changed(READY));
    }

    #[test]
    fn a_claim_that_did_not_go_out_is_made_again() {
        let mut claim = SizeClaim::default();
        assert!(claim.presence_changed(READY));
        assert_eq!(claim.resized(resize(24, true), OFFLINE, true), None);
        assert!(claim.presence_changed(READY));
    }

    #[test]
    fn updates_need_no_focus_but_a_new_size() {
        let mut claim = SizeClaim::default();
        assert_eq!(
            claim.resized(resize(24, false), BESIDE, true),
            Some(Intent::Update)
        );
        assert_eq!(claim.resized(resize(24, false), BESIDE, true), None);
        assert_eq!(claim.resized(resize(24, true), BESIDE, true), None);
        assert_eq!(
            claim.resized(resize(24, true), READY, true),
            Some(Intent::Claim)
        );
    }

    #[test]
    fn older_daemons_hear_only_new_claims() {
        let mut claim = SizeClaim::default();
        assert_eq!(claim.resized(resize(24, false), READY, false), None);
        assert_eq!(
            claim.resized(resize(24, true), READY, false),
            Some(Intent::Claim)
        );
        assert_eq!(claim.resized(resize(24, true), READY, false), None);
        let forced = Resize {
            forced: true,
            ..resize(24, true)
        };
        assert_eq!(claim.resized(forced, READY, false), Some(Intent::Claim));
    }

    #[test]
    fn colors_follow_the_theme_also_from_the_settings() {
        let settings = Presence {
            shown: false,
            ..READY
        };
        let mut claim = ColorClaim::default();
        let mut sync = |colors, presence, used| claim.sync(colors, presence, used, true);
        assert_eq!(sync("light", BESIDE, false), None);
        assert_eq!(sync("light", READY, false), Some(Intent::Claim));
        assert_eq!(sync("light", READY, false), None);
        assert_eq!(sync("light", READY, true), Some(Intent::Claim));
        // Paseo updates only while its app is in front.
        assert_eq!(sync("light", settings, false), None);
        assert_eq!(sync("dark", settings, false), Some(Intent::Update));
        assert_eq!(sync("dark", READY, false), Some(Intent::Claim));
        assert_eq!(sync("dark", OFFLINE, false), None);
        assert_eq!(sync("dark", READY, false), Some(Intent::Claim));
    }
}
