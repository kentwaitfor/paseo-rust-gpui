//! How much of the controls has room beside each other.

/// How much of them shows, from all of it to nearly nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Density {
    #[default]
    Full,
    /// Without arrows and the level of thinking. The options are behind one button.
    Condensed,
    /// Also without the name of the mode.
    Tight,
    /// All is behind the model, as on a phone.
    Compact,
    /// Not even the model has its name.
    IconOnly,
}

const ALL: [Density; 5] = [
    Density::Full,
    Density::Condensed,
    Density::Tight,
    Density::Compact,
    Density::IconOnly,
];

/// What shows at a density.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a part of its own")]
pub struct Presentation {
    pub arrows: bool,
    pub model: bool,
    pub thinking: bool,
    pub mode: bool,
    /// All options are behind one button.
    pub gathers_options: bool,
    /// Everything is behind the button of the model.
    pub folds: bool,
}

impl Density {
    pub fn presentation(self) -> Presentation {
        Presentation {
            arrows: self == Self::Full,
            model: self != Self::IconOnly,
            thinking: matches!(self, Self::Full | Self::Compact),
            mode: self <= Self::Condensed,
            gathers_options: self != Self::Full,
            folds: self >= Self::Compact,
        }
    }
}

/// How large the parts of the row are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// A button with only an icon.
    pub button: f32,
    pub icon: f32,
    /// Between two buttons.
    pub gap: f32,
}

/// At each side of a button with a name.
const PADDING: f32 = 8.;
/// Between an icon, a name and an arrow.
const INNER_GAP: f32 = 4.;
const ARROW: f32 = 14.;
/// The least that is of use of the name of a model, such as "GPT-6…".
const FAMILY: f32 = 56.;
const LETTER: f32 = 7.;
/// A row that is about as wide as it has to be does not go back and forth.
const SLACK: f32 = 12.;

/// How wide the button of an option is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    Icon,
    /// It names what is chosen, with this many letters.
    Name(usize),
}

/// What there is to choose.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parts {
    pub model: bool,
    pub thinking: bool,
    pub mode: bool,
    pub options: Vec<Width>,
}

impl Room {
    /// All of a button with a name but for the name.
    fn around_name(self) -> f32 {
        PADDING * 2. + self.icon + INNER_GAP
    }

    #[expect(clippy::cast_precision_loss, reason = "names are short")]
    fn option(self, width: Width) -> f32 {
        match width {
            Width::Icon => self.button,
            Width::Name(letters) => {
                self.button + INNER_GAP + PADDING * 2. + letters as f32 * LETTER
            }
        }
    }

    /// The least width for a density.
    fn least(self, density: Density, parts: &Parts) -> f32 {
        let around = self.around_name();
        let named = |is_there: bool, width: f32| is_there.then_some(around + width);
        let icon = |is_there: bool| is_there.then_some(self.button);
        let gathered = icon(!parts.options.is_empty());
        let widths = match density {
            Density::Full => {
                let arrow = ARROW + INNER_GAP;
                let options = parts.options.iter().map(|width| self.option(*width));
                [
                    named(parts.model, ARROW + 70.),
                    named(parts.thinking, arrow + 48.),
                    named(parts.mode, arrow + 96.),
                ]
                .into_iter()
                .flatten()
                .chain(options)
                .collect()
            }
            Density::Condensed => vec![
                named(parts.model, 60.),
                icon(parts.thinking),
                named(parts.mode, 96.),
                gathered,
            ]
            .into_iter()
            .flatten()
            .collect(),
            Density::Tight => vec![
                named(parts.model, FAMILY),
                icon(parts.thinking),
                icon(parts.mode),
                gathered,
            ]
            .into_iter()
            .flatten()
            .collect(),
            Density::Compact => vec![around + FAMILY],
            Density::IconOnly => vec![],
        };
        self.row(&widths)
    }

    #[expect(clippy::cast_precision_loss, reason = "there are few buttons")]
    fn row(self, widths: &[f32]) -> f32 {
        let gaps = widths.len().saturating_sub(1) as f32;
        widths.iter().sum::<f32>() + gaps * self.gap
    }
}

/// The most that fits into this width. `now` is what shows so far, and `most` the most that may
/// show, whatever the width.
pub fn density(width: f32, now: Density, most: Density, parts: &Parts, room: Room) -> Density {
    let fits = |density: &Density| {
        let least = room.least(*density, parts);
        let needed = match (*density).cmp(&now) {
            std::cmp::Ordering::Less => least + SLACK,
            std::cmp::Ordering::Equal => least - SLACK,
            std::cmp::Ordering::Greater => least,
        };
        width >= needed
    };
    let allowed = ALL.into_iter().filter(|density| *density >= most);
    allowed.into_iter().find(fits).unwrap_or(Density::IconOnly)
}

/// Whether the level of thinking shows beside the name of the model when all is behind that. It
/// goes before the name is cut. `full` is how wide the button is with both.
pub fn thinking_fits(width: f32, full: f32) -> bool {
    full < width
}

/// These are Paseo's own cases.
#[cfg(test)]
mod tests {
    use super::*;

    const POINTER: Room = Room {
        button: 28.,
        icon: 16.,
        gap: 4.,
    };
    const TOUCH: Room = Room {
        button: 36.,
        icon: 20.,
        gap: 0.,
    };

    fn with(options: &[Width]) -> Parts {
        Parts {
            model: true,
            thinking: true,
            mode: true,
            options: options.into(),
        }
    }

    fn named(name: &str) -> Width {
        Width::Name(name.chars().count())
    }

    fn at(width: f32, now: Density, parts: &Parts, room: Room) -> Density {
        density(width, now, Density::Full, parts, room)
    }

    #[test]
    fn names_go_first_then_buttons_and_then_the_model() {
        let shown = ALL.map(|density| {
            let shown = density.presentation();
            [
                shown.arrows,
                shown.thinking,
                shown.mode,
                shown.model,
                shown.gathers_options,
                shown.folds,
            ]
            .map(u8::from)
        });
        assert_eq!(
            shown,
            [
                [1, 1, 1, 1, 0, 0],
                [0, 0, 1, 1, 1, 0],
                [0, 0, 0, 1, 1, 0],
                [0, 1, 0, 1, 1, 1],
                [0, 0, 0, 0, 1, 1],
            ]
        );
    }

    #[test]
    fn it_does_not_go_back_and_forth() {
        use Density::{Condensed, Full, Tight};
        let parts = with(&[Width::Icon]);
        for (width, now, then) in [
            (420., Full, Full),
            (380., Full, Condensed),
            (290., Condensed, Condensed),
            (280., Condensed, Tight),
            (300., Tight, Tight),
            (312., Tight, Condensed),
        ] {
            assert_eq!(at(width, now, &parts, POINTER), then, "{width} {now:?}");
        }
    }

    #[test]
    fn more_options_need_more_room() {
        use Density::{Condensed, Full};
        let toggle = Width::Icon;
        assert_eq!(at(430., Condensed, &with(&[toggle]), POINTER), Full);
        let parts = with(&[toggle, named("Tools")]);
        assert_eq!(at(430., Condensed, &parts, POINTER), Condensed);
        let parts = with(&[named("A much longer localized feature label")]);
        assert_eq!(at(430., Full, &parts, POINTER), Condensed);
    }

    #[test]
    fn buttons_for_fingers_need_more_room() {
        let parts = with(&[Width::Icon]);
        assert_eq!(at(400., Density::Full, &parts, POINTER), Density::Full);
        assert_eq!(at(400., Density::Full, &parts, TOUCH), Density::Condensed);
        let parts = with(&[Width::Icon, Width::Icon]);
        for (width, now, then) in [
            (280., Density::Full, Density::Tight),
            (240., Density::Tight, Density::Tight),
            (180., Density::Tight, Density::Compact),
            (64., Density::Compact, Density::IconOnly),
        ] {
            assert_eq!(at(width, now, &parts, TOUCH), then, "{width}");
        }
    }

    #[test]
    fn on_a_phone_all_is_behind_the_model_whatever_the_width() {
        let parts = with(&[]);
        let phone = |width| density(width, Density::Compact, Density::Compact, &parts, TOUCH);
        assert_eq!(phone(600.), Density::Compact);
        assert_eq!(phone(96.), Density::Compact);
        assert_eq!(phone(64.), Density::IconOnly);
    }

    #[test]
    fn the_level_goes_before_the_model_is_cut() {
        assert!(thinking_fits(191., 190.));
        assert!(!thinking_fits(203., 203.));
        assert!(!thinking_fits(90., 190.));
    }
}
