//! What a person chose, for everything that shows it.

use std::rc::Rc;

use gpui::{App, Context, px};
use paseo_settings::{DESKTOP_SETTINGS, Desktop, Device, Kept, Settings, ThemeChoice, Write, load};
use paseo_ui::font;
use paseo_ui::storage::Storage;
use paseo_ui::theme::{FontSizes, Preference, ThemeName, set_content_width, set_font_sizes};

/// The choices. Who shows one of them observes this.
pub struct Choices {
    kept: Kept,
    desktop: Desktop,
    storage: Rc<dyn Storage>,
}

impl Choices {
    pub fn load(device: Device, storage: Rc<dyn Storage>) -> Self {
        let loaded = load(device, |name| storage.read(name));
        let this = Self {
            kept: loaded.kept,
            desktop: Desktop::read(storage.read(DESKTOP_SETTINGS).as_deref()),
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
        self.set_look(cx);
        cx.notify();
    }

    /// Whether the system plays a sound with a notice of the desktop app.
    pub const fn plays_sound(&self) -> bool {
        self.desktop.plays_sound()
    }

    pub fn play_sound(&mut self, plays_sound: bool, cx: &mut Context<Self>) {
        let write = self.desktop.play_sound(plays_sound);
        self.write(&write);
        cx.notify();
    }

    /// Draws the app with the fonts and the width that were chosen.
    pub fn set_look(&self, cx: &mut App) {
        let own = self.settings();
        let sizes = FontSizes::new(
            own.interface_size.pixels(),
            own.content_size.pixels(),
            own.code_size.pixels(),
        );
        set_font_sizes(sizes, cx);
        #[expect(clippy::cast_precision_loss, reason = "No window is that wide")]
        let width = own.content_width.most().map(|width| px(width as f32));
        set_content_width(width, cx);
        font::choose(&own.interface_font.names(), &own.code_font.names(), cx);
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
