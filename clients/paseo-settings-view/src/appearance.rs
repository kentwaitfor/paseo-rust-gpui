//! How the app looks.

use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, SharedString, Window, div, px};
use paseo_settings::{ContentWidth, FontFamily, Width};
use paseo_ui::control::Press;
use paseo_ui::font;
use paseo_ui::layout::Sizing;
use paseo_ui::segments::{Segment, close_segments};
use paseo_ui::theme::{ActiveTheme, prefer};

use crate::choices::{Choices, preference};
use crate::names;
use crate::preview::{Look, preview};
use crate::select::{Question, Select, colors};
use crate::theme_tile::themes;
use crate::typed::{Typed, TypedField, digits};
use paseo_ui::card::{Room, card, row, rows, section};

/// Nobody can keep a larger one, but it can be typed.
const LARGEST_SHOWN: u32 = 200;

pub(crate) struct Appearance {
    choices: Entity<Choices>,
    fonts: Vec<Entity<TypedField>>,
    syntax: Entity<Select>,
    is_compact: bool,
    sizing: Sizing,
}

impl Appearance {
    pub(crate) fn new(
        choices: Entity<Choices>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&choices, |_, _, cx| cx.notify()).detach();
        let mut fonts = vec![
            Typed::InterfaceSize,
            Typed::ContentSize,
            Typed::CodeFont,
            Typed::CodeSize,
        ];
        // Paseo's phone app always has the system's.
        if !cfg!(target_os = "ios") {
            fonts.insert(0, Typed::InterfaceFont);
        }
        let field = |what| {
            let field = cx.new(|cx| TypedField::new(what, &choices, window, cx));
            // The preview shows what is typed at once.
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        };
        let fonts = fonts.into_iter().map(field).collect();
        let syntax = cx.new(|cx| Select::new(Question::Syntax, choices.clone(), cx));
        cx.observe(&syntax, |_, _, cx| cx.notify()).detach();
        Self {
            choices,
            fonts,
            syntax,
            is_compact: false,
            sizing: Sizing::Pointer,
        }
    }

    /// Call it before each time it is drawn.
    pub(crate) const fn fit(&mut self, is_compact: bool, sizing: Sizing) {
        (self.is_compact, self.sizing) = (is_compact, sizing);
    }

    fn themes(&self, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let chosen = self.choices.read(cx).settings().theme;
        let choose = |choice| -> Press {
            Box::new(cx.listener(move |this, _, window, cx| {
                this.choices.update(cx, |choices, cx| {
                    choices.change(|settings| settings.theme = choice, cx);
                });
                prefer(preference(choice), window, cx);
            }))
        };
        let themes = themes(chosen, self.is_compact, choose, theme, window);
        card(theme).p_3().child(themes)
    }

    fn width(&self, window: &Window, cx: &Context<Self>) -> Div {
        let chosen = self.choices.read(cx).settings().content_width;
        let segments = Width::ALL.iter().map(|width| Segment {
            name: names::content_width(width.as_str()),
            label: match width {
                Width::Default => "Default".into(),
                Width::Wide => "Wide".into(),
                Width::Full => "Full".into(),
            },
            icon: None,
            is_selected: chosen == ContentWidth::Chosen(*width),
            why_not: None,
            tooltip: None,
            is_disabled: false,
            on_choose: Box::new(cx.listener(|this, _, _, cx| {
                this.choices.update(cx, |choices, cx| {
                    let width = ContentWidth::Chosen(*width);
                    choices.change(|settings| settings.content_width = width, cx);
                });
            })),
        });
        let segments = close_segments(names::CONTENT_WIDTH, segments, self.sizing, window, cx);
        let hint: SharedString = match chosen {
            ContentWidth::Chosen(_) => "Width of chat, composer, and Markdown previews".into(),
            ContentWidth::Pixels(width) => format!("Custom width · {width} px").into(),
        };
        let control = (segments.into_any_element(), Room::Own);
        row(
            ("Content width".into(), Some(hint)),
            control,
            self.sizing,
            cx.theme(),
            window,
        )
    }

    /// With what the fields say now.
    fn look(&self, cx: &App) -> Look {
        let theme = cx.theme();
        let text = |what| {
            let mut fonts = self.fonts.iter().map(|own| own.read(cx));
            fonts.find(|own| own.is(what)).map(|own| own.text(cx))
        };
        let size = |what, kept| {
            let typed = text(what).and_then(|text| digits(text).parse::<u32>().ok());
            typed.map_or(kept, |size| px(size.min(LARGEST_SHOWN) as f32))
        };
        let family = text(Typed::CodeFont).and_then(FontFamily::new);
        Look {
            content_size: size(Typed::ContentSize, theme.font_sizes.content),
            code_size: size(Typed::CodeSize, theme.font_sizes.code),
            code_font: font::code_of(&family.unwrap_or_default().names(), cx),
            syntax: colors(self.choices.read(cx).settings().syntax_theme),
        }
    }
}

impl Render for Appearance {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizing = self.sizing;
        let mut fonts = vec![];
        for own in &self.fonts {
            fonts.push(own.update(cx, |field, cx| field.row(sizing, window, cx)));
        }
        let syntax = self
            .syntax
            .update(cx, |select, cx| select.row(sizing, window, cx));
        let theme = cx.theme();
        let layout = rows([self.width(window, cx)], theme);
        // The parts of a section are 12 apart there, and the preview adds 16.
        let preview = div().pt_7().child(preview(&self.look(cx), cx));
        let syntax = div().child(rows([syntax], theme)).child(preview);
        div()
            .child(section("Theme", self.themes(window, cx), theme, window))
            .child(section("Fonts", rows(fonts, theme), theme, window))
            .child(section("Layout", layout, theme, window))
            .child(section("Syntax", syntax, theme, window))
    }
}
