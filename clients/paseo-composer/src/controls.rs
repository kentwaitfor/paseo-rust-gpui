//! What the user can choose for an agent below its box: the model, how much it thinks, the mode it
//! works in, and the options that its provider has.

mod facts;
mod home;
mod labels;
pub(crate) mod models;
mod options;
mod room;
mod shown;

pub use facts::facts;
pub use home::{Block, Escape, HomeRow, Page, Pick, Selection, Subject};
pub use labels::{mode_label, short_model_label, thinking_label};
pub use models::{Chosen, Level, Model, Runs, model_name};
pub(crate) use options::shapes;
pub use options::{Highlight, SelectOption, Shape, ToggleOption, highlight, options};
pub use room::{Density, Parts, Presentation, Room, Width, density, thinking_fits};
pub(crate) use shown::Drafted;
pub use shown::{Controls, Mode, ModeSign};

/// The choice after this one, and the first after the last. `None` if there is nothing to change.
pub fn next<'a>(ids: &[&'a str], chosen: Option<&str>) -> Option<&'a str> {
    if ids.len() < 2 {
        return None;
    }
    let at = ids.iter().position(|id| Some(*id) == chosen);
    ids.get((at.unwrap_or(0) + 1) % ids.len()).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_choice_goes_around() {
        let modes = ["plan", "build", "full-access"];
        assert_eq!(next(&modes, Some("build")), Some("full-access"));
        assert_eq!(next(&modes, Some("full-access")), Some("plan"));
        // The first counts as chosen if none that is there is.
        assert_eq!(next(&modes, Some("gone")), Some("build"));
        assert_eq!(next(&modes, None), Some("build"));
        assert_eq!(next(&modes[..1], Some("plan")), None);
    }
}
