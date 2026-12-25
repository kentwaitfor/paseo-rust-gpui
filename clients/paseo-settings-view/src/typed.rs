//! Settings that a person types.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, Pixels, TextInputAction, Window, div, px};
use paseo_settings::{FontFamily, FontSize, Scrollback, Settings, SizeOf};
use paseo_ui::form::{State, field};
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::text_field::{Help, Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;

use crate::choices::Choices;
use crate::names;
use paseo_ui::card::{Room, line, row};

/// Paseo's list for a web page. Its phone app says "System default" there.
const OWN_INTERFACE: &str = "system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif";
const OWN_CODE: &str =
    "SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', 'Courier New', monospace";
const SYSTEM: &str = "System default";
const IS_PHONE: bool = cfg!(target_os = "ios");

const SIZE_WIDTH: Pixels = px(64.);
const SCROLLBACK_WIDTH: Pixels = px(112.);

/// Something that a person types. It is kept when the field loses the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Typed {
    InterfaceFont,
    InterfaceSize,
    ContentSize,
    CodeFont,
    CodeSize,
    Scrollback,
}

impl Typed {
    const fn name(self) -> Name {
        match self {
            Self::InterfaceFont => names::INTERFACE_FONT,
            Self::InterfaceSize => names::INTERFACE_SIZE,
            Self::ContentSize => names::CONTENT_SIZE,
            Self::CodeFont => names::CODE_FONT,
            Self::CodeSize => names::CODE_SIZE,
            Self::Scrollback => names::SCROLLBACK,
        }
    }

    /// Its title, what it is for, and what a screen reader calls the field.
    const fn texts(self) -> [&'static str; 3] {
        match self {
            Self::InterfaceFont => [
                "Interface font",
                "Used across the app. Leave empty for the system default",
                "Interface font family",
            ],
            Self::InterfaceSize => [
                "Interface size",
                "Used for navigation, controls, and labels",
                "Interface font size",
            ],
            Self::ContentSize => [
                "Content size",
                "Used for chat text and rendered Markdown",
                "Content font size",
            ],
            Self::CodeFont => [
                "Code font",
                "Used in code, diffs, and the terminal output. Leave empty for the system default",
                "Code font family",
            ],
            Self::CodeSize => [
                "Code size",
                "Used for code, diffs, and terminal output",
                "Code font size",
            ],
            Self::Scrollback => [
                "Terminal scrollback",
                "Lines kept in the built-in terminal buffer",
                "Terminal scrollback lines",
            ],
        }
    }

    /// What the field says while it is empty, for a font.
    const fn own(self) -> Option<&'static str> {
        match self {
            Self::InterfaceFont | Self::CodeFont if IS_PHONE => Some(SYSTEM),
            Self::InterfaceFont => Some(OWN_INTERFACE),
            Self::CodeFont => Some(OWN_CODE),
            Self::InterfaceSize | Self::ContentSize | Self::CodeSize | Self::Scrollback => None,
        }
    }

    fn kept(self, settings: &Settings) -> String {
        match self {
            Self::InterfaceFont => settings.interface_font.as_str().to_owned(),
            Self::InterfaceSize => settings.interface_size.pixels().to_string(),
            Self::ContentSize => settings.content_size.pixels().to_string(),
            Self::CodeFont => settings.code_font.as_str().to_owned(),
            Self::CodeSize => settings.code_size.pixels().to_string(),
            Self::Scrollback => settings.scrollback.lines().to_string(),
        }
    }

    /// What is no font or no size changes nothing.
    fn keep(self, text: &str, settings: &mut Settings) {
        fn take<T>(slot: &mut T, typed: Option<T>) {
            if let Some(typed) = typed {
                *slot = typed;
            }
        }
        fn size<For: SizeOf>(text: &str) -> Option<FontSize<For>> {
            FontSize::typed(&digits(text))
        }
        match self {
            Self::InterfaceFont => take(&mut settings.interface_font, FontFamily::new(text)),
            Self::InterfaceSize => take(&mut settings.interface_size, size(text)),
            Self::ContentSize => take(&mut settings.content_size, size(text)),
            Self::CodeFont => take(&mut settings.code_font, FontFamily::new(text)),
            Self::CodeSize => take(&mut settings.code_size, size(text)),
            Self::Scrollback => take(&mut settings.scrollback, Scrollback::typed(&digits(text))),
        }
    }
}

/// Paseo ignores everything else in the field of a size.
pub(crate) fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// A row with the field for one of them.
pub(crate) struct TypedField {
    what: Typed,
    choices: Entity<Choices>,
    field: Entity<TextField>,
    /// To see when it changes elsewhere.
    kept: String,
}

impl TypedField {
    pub(crate) fn new(
        what: Typed,
        choices: &Entity<Choices>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(choices, window, Self::follow).detach();
        let kept = what.kept(choices.read(cx).settings());
        let help = Help {
            knows_words: false,
            action: TextInputAction::Done,
        };
        let field = cx.new(|cx| {
            let label = what.texts()[2];
            let mut field = TextField::new(what.name(), label, Kind::Line, window, cx)
                .help(help)
                .clear_placeholder();
            match what.own() {
                Some(own) => field.set_placeholder(own, cx),
                None => field = field.select_all_on_focus().at_end(),
            }
            field.set_text(&kept, window, cx);
            field
        });
        cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
            TextFieldEvent::Changed | TextFieldEvent::Focused => cx.notify(),
            // It then loses the keyboard, as in Paseo.
            TextFieldEvent::Return => window.blur(cx),
            TextFieldEvent::Blurred => this.keep(window, cx),
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => {}
        })
        .detach();
        Self {
            what,
            choices: choices.clone(),
            field,
            kept,
        }
    }

    /// What the field says now.
    pub(crate) fn text<'a>(&self, cx: &'a gpui::App) -> &'a str {
        self.field.read(cx).text()
    }

    pub(crate) fn is(&self, what: Typed) -> bool {
        self.what == what
    }

    fn keep(&self, window: &Window, cx: &mut Context<Self>) {
        let text = self.text(cx).to_owned();
        let before = self.choices.read(cx).settings();
        let mut after = before.clone();
        self.what.keep(&text, &mut after);
        let kept = self.what.kept(&after);
        if after != *before {
            self.choices.update(cx, |choices, cx| {
                choices.change(|settings| *settings = after, cx);
            });
        }
        // It shows what is kept, whatever was typed.
        if kept != text {
            self.field
                .update(cx, |field, cx| field.set_text(&kept, window, cx));
        }
        cx.notify();
    }

    fn follow(&mut self, choices: Entity<Choices>, window: &mut Window, cx: &mut Context<Self>) {
        let kept = self.what.kept(choices.read(cx).settings());
        if self.kept != kept {
            self.field
                .update(cx, |field, cx| field.set_text(&kept, window, cx));
            self.kept = kept;
        }
    }

    pub(crate) fn row(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let [title, hint, _] = self.what.texts();
        let frame = names::frame(&self.what.name());
        let field = field(frame, &self.field, State::Usual, sizing, window, cx);
        let control = match self.what {
            Typed::InterfaceFont | Typed::CodeFont => (field.into_any_element(), Room::Fill),
            Typed::Scrollback => (field.w(SCROLLBACK_WIDTH).into_any_element(), Room::Own),
            Typed::InterfaceSize | Typed::ContentSize | Typed::CodeSize => {
                let size = theme.font_sizes.base;
                let unit = div()
                    .named(names::text(&format!("px of {title}")))
                    .text_size(size)
                    .line_height(line(size, window))
                    .text_color(theme.colors.foreground_muted)
                    .child("px");
                let field = field.w(SIZE_WIDTH);
                let both = div().flex().items_center().gap_2().child(field).child(unit);
                (both.into_any_element(), Room::Own)
            }
        };
        row(
            (title.into(), Some(hint.into())),
            control,
            sizing,
            theme,
            window,
        )
    }
}
