//! The names of what this crate draws. Paseo has only the first one.

use paseo_setup::Step;
use paseo_ui::names::Name;

pub const SETUP: Name = Name::new("onboarding-modal");

pub const SKIP: Name = Name::new("onboarding-skip");
pub const BACK: Name = Name::new("onboarding-back");
pub const CONTINUE: Name = Name::new("onboarding-continue");

pub const TITLE: Name = Name::new("onboarding-title");
pub const DESCRIPTION: Name = Name::new("onboarding-description");
pub const PANE: Name = Name::new("onboarding-pane");

pub const ADD_PROJECT: Name = Name::new("onboarding-add-project");
pub const TOOLS: Name = Name::new("onboarding-enable-tools");

/// A step in the list.
pub const fn step(step: Step) -> Name {
    Name::new(match step {
        Step::Appearance => "onboarding-step-appearance",
        Step::Providers => "onboarding-step-providers",
        Step::Projects => "onboarding-step-projects",
        Step::Orchestration => "onboarding-step-orchestration",
    })
}
