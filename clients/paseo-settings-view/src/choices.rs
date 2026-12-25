//! What a person chose, for everything that shows it.

use std::rc::Rc;

use gpui::Context;
use paseo_settings::{Device, Kept, Settings, ThemeChoice, Write, load};
use paseo_ui::storage::Storage;
use paseo_ui::theme::{Preference, ThemeName};

/// The choices. Who shows one of them observes this.
pub struct Choices {
    kept: Kept,
    storage: Rc<dyn Storage>,
}

impl Choices {
    pub fn load(device: Device, storage: Rc<dyn Storage>) -> Self {
        let loaded = load(device, |name| storage.read(name));
        let this = Self {
            kept: loaded.kept,
            storage,
        };
        for write in &loaded.writes {
            this.write(write);
        }
        this
    }

    pub const fn settings(&self) -> &Settings {
        self.kept.settings()
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let write = self.kept.change(change);
        self.write(&write);
        cx.notify();
    }

    fn write(&self, Write { name, text }: &Write) {
        self.storage.write(name, text);
    }

    pub const fn preference(&self) -> Preference {
        preference(self.settings().theme)
    }
}

/// A theme that a plugin brought is missing as long as there are no plugins. Paseo then follows the
/// system, too.
pub(crate) const fn preference(choice: ThemeChoice) -> Preference {
    Preference::Always(match choice {
        ThemeChoice::Auto | ThemeChoice::Plugin => return Preference::Auto,
        ThemeChoice::Light => ThemeName::Light,
        ThemeChoice::Dark => ThemeName::Dark,
        ThemeChoice::Zinc => ThemeName::Zinc,
        ThemeChoice::Midnight => ThemeName::Midnight,
        ThemeChoice::Claude => ThemeName::Claude,
        ThemeChoice::Ghostty => ThemeName::Ghostty,
        ThemeChoice::Nikus => ThemeName::Nikus,
        ThemeChoice::PureBlack => ThemeName::PureBlack,
    })
}
