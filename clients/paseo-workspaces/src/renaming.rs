//! Another title for a workspace, written in its place in the list.

/// Someone writes a title, or the daemon is asked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renaming {
    /// What there was to begin with. A title that comes from elsewhere meanwhile does not count.
    before: String,
    phase: Phase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Writing,
    /// With the title that the daemon told last.
    Saving {
        seen: Option<String>,
    },
    /// The daemon agrees before it tells the new title. Until then the old one would show again.
    Saved {
        seen: Option<String>,
        accepted: Option<String>,
    },
}

/// What becomes of a written title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// There is nothing to change.
    Same,
    Save(String),
}

impl Renaming {
    pub const fn new(before: String) -> Self {
        Self {
            before,
            phase: Phase::Writing,
        }
    }

    pub fn before(&self) -> &str {
        &self.before
    }

    pub fn is_writing(&self) -> bool {
        self.phase == Phase::Writing
    }

    /// The user is done. `title` is the one that the workspace has now. `None` if they were before.
    pub fn commit(&mut self, text: &str, title: Option<&str>) -> Option<Written> {
        if !self.is_writing() {
            return None;
        }
        let text = text.trim();
        if text.is_empty() || text == self.before {
            return Some(Written::Same);
        }
        self.phase = Phase::Saving {
            seen: title.map(Into::into),
        };
        Some(Written::Save(text.into()))
    }

    /// The daemon agreed to this title.
    pub fn accept(&mut self, title: Option<String>) {
        if let Phase::Saving { seen } = &mut self.phase {
            self.phase = Phase::Saved {
                seen: seen.take(),
                accepted: title,
            };
        }
    }

    /// Hears the title that the workspace has now. True once the list can show it again: it is the
    /// new one, or one that came after it.
    pub fn follow(&mut self, title: Option<&str>) -> bool {
        match &mut self.phase {
            Phase::Writing => false,
            Phase::Saving { seen } => {
                if seen.as_deref() != title {
                    *seen = title.map(Into::into);
                }
                false
            }
            Phase::Saved { seen, accepted } => {
                accepted.as_deref() == title || seen.as_deref() != title
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saving() -> Renaming {
        let mut renaming = Renaming::new("old".into());
        let written = renaming.commit(" new ", None);
        assert_eq!(written, Some(Written::Save("new".into())));
        renaming
    }

    #[test]
    fn a_title_is_saved_once_and_only_if_it_is_new() {
        for text in ["", "  ", "old", " old "] {
            let mut renaming = Renaming::new("old".into());
            assert_eq!(renaming.commit(text, None), Some(Written::Same), "{text:?}");
        }
        assert_eq!(saving().commit("newer", None), None);
    }

    #[test]
    fn the_field_stays_until_the_list_has_the_title() {
        let mut renaming = saving();
        assert!(!renaming.follow(None));
        renaming.accept(Some("new".into()));
        assert!(!renaming.follow(None), "it would show the old one again");
        assert!(renaming.follow(Some("new")));
    }

    #[test]
    fn a_title_can_come_before_the_answer() {
        let mut renaming = saving();
        assert!(!renaming.follow(Some("new")));
        renaming.accept(Some("new".into()));
        assert!(renaming.follow(Some("new")));
    }

    #[test]
    fn a_later_title_from_elsewhere_ends_it_too() {
        let mut renaming = saving();
        assert!(!renaming.follow(Some("theirs")));
        renaming.accept(Some("new".into()));
        assert!(
            !renaming.follow(Some("theirs")),
            "it came before the answer"
        );
        assert!(renaming.follow(Some("theirs again")));
    }
}
