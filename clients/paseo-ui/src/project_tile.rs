//! The picture of a project: its icon, or a letter on a color if it has none.

use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{App, Div, Global, Pixels, StyleRefinement, Window, div, px};

use crate::color::Color;
use crate::content::{Picture, thumbnail};

/// The order is part of it: with another one, every project would change its color.
const IDENTITIES: [Color; 10] = [
    Color::hex(0x7a6aa8),
    Color::hex(0x3d7ea6),
    Color::hex(0x388068),
    Color::hex(0xa4673a),
    Color::hex(0xb05c80),
    Color::hex(0x6a70b8),
    Color::hex(0x368080),
    Color::hex(0xb06260),
    Color::hex(0x8f7838),
    Color::hex(0x5179b0),
];

/// The color that a project or a person has everywhere.
pub fn identity(key: &str) -> Color {
    let first_unit = |letter: char| u32::from(letter.encode_utf16(&mut [0; 2])[0]);
    let hash = key
        .chars()
        .map(first_unit)
        .fold(0_u32, |hash, unit| hash.wrapping_mul(31).wrapping_add(unit));
    IDENTITIES[hash as usize % IDENTITIES.len()]
}

/// The first letter of the last part of a name such as "owner/repository".
pub fn initial_of_last(name: &str) -> Option<String> {
    let last = name.trim().rsplit('/').find(|part| !part.is_empty());
    initial(last.unwrap_or(name))
}

/// The first letter of the whole name.
pub fn initial(name: &str) -> Option<String> {
    let first = name.trim().chars().next()?;
    first.to_uppercase().next().map(String::from)
}

/// A project of a daemon, by the ids of both.
type Home = (String, String);

/// The icons that are loaded, for everything that draws a [`project_tile`].
#[derive(Debug, Default)]
pub struct ProjectIcons {
    all: HashMap<Home, Picture>,
    /// Several daemons can have the same project. This one shows for its key.
    homes: HashMap<String, Home>,
}

impl Global for ProjectIcons {}

impl ProjectIcons {
    pub fn show(&mut self, host: &str, project: &str, picture: Picture) {
        self.all.insert((host.into(), project.into()), picture);
    }

    /// The letter shows again.
    pub fn clear(&mut self, host: &str, project: &str) {
        self.all.remove(&(host.into(), project.into()));
    }

    pub fn forget_host(&mut self, host: &str) {
        self.all.retain(|(own, _), _| own != host);
    }

    /// Takes the host and the id of the project that shows for each key.
    pub fn stand_for(&mut self, homes: HashMap<String, (String, String)>) {
        self.homes = homes;
    }

    pub fn of(&self, host: &str, project: &str) -> Option<&Picture> {
        self.all.get(&(host.into(), project.into()))
    }

    pub fn of_key(&self, key: &str) -> Option<&Picture> {
        self.all.get(self.homes.get(key)?)
    }
}

/// Its styles count for the letter only.
#[derive(IntoElement)]
pub struct ProjectTile {
    key: String,
    shows: Shows,
    size: Pixels,
    letter: Div,
}

enum Shows {
    IconOfKey,
    IconOf(Home),
    Given(Option<Picture>),
}

/// `key` decides the color, and which icon it is. The size of the letter is up to whoever draws it.
pub fn project_tile(key: &str, initial: Option<String>, size: Pixels) -> ProjectTile {
    let letter = div()
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded((size / 4.).round())
        .bg(identity(key))
        .text_color(Color::WHITE)
        .children(initial);
    ProjectTile {
        key: key.into(),
        shows: Shows::IconOfKey,
        size,
        letter,
    }
}

impl ProjectTile {
    /// With the icon that the project has on this host.
    #[must_use]
    pub fn on(mut self, host: &str, project: &str) -> Self {
        self.shows = Shows::IconOf((host.into(), project.into()));
        self
    }

    /// In place of the icon that the project has. `None` for the letter.
    #[must_use]
    pub fn showing(mut self, picture: Option<Picture>) -> Self {
        self.shows = Shows::Given(picture);
        self
    }
}

impl Styled for ProjectTile {
    fn style(&mut self) -> &mut StyleRefinement {
        self.letter.style()
    }
}

impl RenderOnce for ProjectTile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let icons = cx.try_global::<ProjectIcons>();
        let picture = match &self.shows {
            Shows::IconOfKey => icons.and_then(|icons| icons.of_key(&self.key)),
            Shows::IconOf((host, project)) => icons.and_then(|icons| icons.of(host, project)),
            Shows::Given(picture) => picture.as_ref(),
        };
        let place = div().size(self.size).flex_none();
        match picture {
            // The corners are the user's own.
            Some(Picture::Ready(bitmap)) => {
                place.child(thumbnail(bitmap.clone(), self.size, px(0.)))
            }
            // A browser leaves the place empty, and an iPhone shows the letter.
            Some(Picture::Unavailable) if !cfg!(target_os = "ios") => place,
            _ => self.letter,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_known_by_its_letter_and_color() {
        for (name, letter) in [
            ("owner/repository", Some("R")),
            ("ärger", Some("Ä")),
            (" x/ ", Some("X")),
            ("//", Some("/")),
            ("a/ß", Some("S")),
            ("", None),
        ] {
            assert_eq!(initial_of_last(name).as_deref(), letter, "{name:?}");
        }
        assert_eq!(initial(" owner/repository").as_deref(), Some("O"));
        // The original gives these the same.
        for (key, color) in [
            ("", 0),
            ("remote:github.com/a/b", 7),
            ("/work/ä", 3),
            ("😀", 7),
        ] {
            assert!(identity(key) == IDENTITIES[color], "{key:?}");
        }
    }
}
