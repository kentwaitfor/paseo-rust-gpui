//! What the user chooses as the icon of a project, before it is saved.

use std::sync::Arc;

/// What the icon is to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewIcon {
    /// What the daemon finds in the folder of the project.
    Automatic,
    Picture(Arc<[u8]>),
    /// The address of a picture, or of a website that has an icon.
    From(String),
}

/// A file that the user chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    pub name: String,
    pub bytes: Arc<[u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Unchanged,
    Automatic,
    Picked,
    Address,
}

/// The icon in the form for a project.
#[derive(Debug, Clone)]
pub struct IconDraft {
    has_own: bool,
    choice: Choice,
    picked: Option<Picked>,
    address: String,
}

impl IconDraft {
    /// `has_own` tells whether somebody chose the icon that the project has now.
    pub const fn new(has_own: bool) -> Self {
        Self {
            has_own,
            choice: Choice::Unchanged,
            picked: None,
            address: String::new(),
        }
    }

    pub fn pick(&mut self, picked: Picked) {
        self.picked = Some(picked);
        self.choice = Choice::Picked;
    }

    /// Without an address, the file that was chosen before counts again.
    pub fn set_address(&mut self, address: &str) {
        address.clone_into(&mut self.address);
        self.choice = if !address.trim().is_empty() {
            Choice::Address
        } else if self.picked.is_some() {
            Choice::Picked
        } else {
            Choice::Unchanged
        };
    }

    /// Forgets what was chosen. The field for the address has to be emptied as well.
    pub fn use_automatic(&mut self) {
        self.picked = None;
        self.address.clear();
        self.choice = if self.has_own {
            Choice::Automatic
        } else {
            Choice::Unchanged
        };
    }

    /// `None` if it stays as it is.
    pub fn wanted(&self) -> Option<NewIcon> {
        match self.choice {
            Choice::Unchanged => None,
            Choice::Automatic => self.has_own.then_some(NewIcon::Automatic),
            Choice::Picked => {
                let picked = self.picked.as_ref()?;
                Some(NewIcon::Picture(picked.bytes.clone()))
            }
            Choice::Address => Some(NewIcon::From(self.address.trim().into())),
        }
    }

    /// The file that shows as the icon.
    pub fn picked(&self) -> Option<&Picked> {
        let picked = self.picked.as_ref();
        picked.filter(|_| self.choice == Choice::Picked)
    }

    /// The file that was chosen last, also if something else counts now.
    pub const fn last_picked(&self) -> Option<&Picked> {
        self.picked.as_ref()
    }

    /// Whether the icon that the project has now is to see. The daemon has yet to find the automatic
    /// one, so nobody knows how that looks.
    pub fn shows_current(&self) -> bool {
        matches!(self.choice, Choice::Unchanged | Choice::Address)
    }

    /// Whether the project would have an icon that somebody chose.
    pub fn can_use_automatic(&self) -> bool {
        match self.wanted() {
            Some(wanted) => wanted != NewIcon::Automatic,
            None => self.has_own,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Picked {
        Picked {
            name: "a.png".into(),
            bytes: [1, 2].into(),
        }
    }

    #[test]
    fn an_emptied_address_goes_back_to_the_file() {
        let mut draft = IconDraft::new(false);
        assert!(draft.wanted().is_none() && !draft.can_use_automatic());
        draft.pick(file());
        draft.set_address(" https://example.com ");
        let address = NewIcon::From("https://example.com".into());
        assert_eq!(draft.wanted(), Some(address));
        assert!(draft.picked().is_none() && draft.shows_current());
        draft.set_address(" ");
        assert_eq!(draft.wanted(), Some(NewIcon::Picture([1, 2].into())));
        assert!(draft.picked().is_some() && draft.can_use_automatic());
    }

    #[test]
    fn automatic_changes_only_an_own_icon() {
        for (has_own, wanted) in [(true, Some(NewIcon::Automatic)), (false, None)] {
            let mut draft = IconDraft::new(has_own);
            assert_eq!(draft.can_use_automatic(), has_own);
            draft.pick(file());
            draft.use_automatic();
            assert_eq!(draft.wanted(), wanted);
            assert_eq!(draft.shows_current(), !has_own);
            assert!(!draft.can_use_automatic() && draft.picked().is_none());
        }
    }
}
