//! The labels of a workspace: how they look in its row, and the menu that chooses and makes them.

mod chips;
mod choosing;
mod managing;
mod new;
mod swatches;

use paseo_ui::color::Color;
use paseo_ui::theme::{Scheme, Theme};
use paseo_workspaces::LabelColor;

pub(crate) use self::chips::chips;
pub(crate) use self::choosing::{Labelling, entry, opens_form};
pub use self::managing::{ManageLabels, ManageLabelsEvent};
pub(crate) use self::new::FormEvent;

/// The colors for a dark theme are there in Paseo's light one too, except in its phone app. A style
/// of its web app does not know the theme, and the app for the desktop is the web app.
const fn scheme(theme: &Theme) -> Scheme {
    match cfg!(target_os = "ios") {
        true => theme.scheme,
        false => Scheme::Dark,
    }
}

/// The color of a label in a text or a dot. It is as easy to read as the colors of states.
pub(crate) fn ink(color: LabelColor, theme: &Theme) -> Color {
    Color::hex(match scheme(theme) {
        Scheme::Light => match color {
            LabelColor::Violet => 0x6d49b5,
            LabelColor::Sky => 0x3d6985,
            LabelColor::Emerald => 0x3e6e5d,
            LabelColor::Orange => 0x845838,
            LabelColor::Pink => 0x974168,
            LabelColor::Indigo => 0x5251c2,
            LabelColor::Teal => 0x3e6d6c,
            LabelColor::Red => 0x9c4243,
            LabelColor::Amber => 0x716239,
            LabelColor::Blue => 0x39649e,
        },
        Scheme::Dark => match color {
            LabelColor::Violet => 0xa392d5,
            LabelColor::Sky => 0x6aa6ce,
            LabelColor::Emerald => 0x6cae96,
            LabelColor::Orange => 0xcc8f64,
            LabelColor::Pink => 0xd87da3,
            LabelColor::Indigo => 0x9299d5,
            LabelColor::Teal => 0x6cacab,
            LabelColor::Red => 0xd88381,
            LabelColor::Amber => 0xb29d64,
            LabelColor::Blue => 0x7ba1d5,
        },
    })
}

/// Below a text in the same color.
fn ground(color: LabelColor, theme: &Theme) -> Color {
    let alpha = match scheme(theme) {
        Scheme::Light => 0x1f,
        Scheme::Dark => 0x29,
    };
    ink(color, theme).alpha(alpha as f32 / 255.)
}
