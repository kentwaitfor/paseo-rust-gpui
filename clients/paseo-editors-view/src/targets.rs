//! What the button offers.

use paseo_editors::{Offer, chosen};
use paseo_git_actions::Forge;
use paseo_references::Page;

use crate::drawing::Drawing;

/// What is known of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shown {
    /// The programs of this device. Empty if the daemon is on another one, because the paths are the
    /// daemon's.
    pub programs: Vec<Offer>,
    /// The page of the file in front or of the branch.
    pub page: Option<Page>,
    /// The ID that the person chose for the project.
    pub wanted: Option<String>,
    /// The name of the file in front, if a file is there.
    pub file: Option<String>,
}

/// What a press opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opens {
    /// The ID of a program. It gets the file in front, or else the folder of the workspace.
    Program(&'static str),
    /// The address of a page.
    Page(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub id: String,
    pub label: String,
    pub drawing: Drawing,
    pub opens: Opens,
}

/// The programs in Paseo's order, and then the page.
#[derive(Debug, Default)]
pub(crate) struct Targets {
    pub all: Vec<Target>,
    /// Which of them the button opens.
    pub first: usize,
}

impl Targets {
    pub(crate) fn of(shown: &Shown) -> Self {
        // Paseo's phone app has no such button.
        if cfg!(target_os = "ios") {
            return Self::default();
        }
        let programs = shown.programs.iter().map(|program| Target {
            id: program.id.into(),
            label: program.label.into(),
            drawing: Drawing::Program(program.icon),
            opens: Opens::Program(program.id),
        });
        let page = shown.page.iter().map(|page| {
            let forge = Forge::new(Some(&page.forge));
            Target {
                id: page.forge.clone(),
                label: forge.name().into(),
                drawing: Drawing::Forge(forge),
                opens: Opens::Page(page.address.clone()),
            }
        });
        let all: Vec<_> = programs.chain(page).collect();
        let ids: Vec<_> = all.iter().map(|target| &*target.id).collect();
        let first = chosen(&ids, shown.wanted.as_deref());
        let first = ids.iter().position(|id| Some(*id) == first).unwrap_or(0);
        Self { all, first }
    }

    pub(crate) fn first(&self) -> Option<&Target> {
        self.all.get(self.first)
    }
}
