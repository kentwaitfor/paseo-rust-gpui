//! The dialog that lists the shortcuts and finds them.

use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, EventEmitter, FontWeight, Role, SharedString, Stateful,
    Subscription, Window, div, px,
};
use paseo_shortcuts::{Platform, Row, Section, Shortcuts};

use crate::font::lines;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::sheet::{Done, Filling};
use crate::shortcut::badge;
use crate::text_field::{Kind, TextField, TextFieldEvent};
use crate::theme::{ActiveTheme, radius};

pub const DIALOG: Name = Name::new("keyboard-shortcuts-dialog");
pub const CONTENT: Name = Name::new("keyboard-shortcuts-dialog-content");
/// Not in Paseo.
pub const SEARCH: Name = Name::new("keyboard-shortcuts-dialog-search");

const NOT_SET: &str = "Not set";

/// Of a row, by the [`Row::id`] of its shortcut.
pub fn row_name(id: &str) -> Name {
    Name::of("shortcut-help-row", id)
}

/// Shows what the shortcuts are at the moment. One without keys is listed too.
pub struct ShortcutsDialog {
    shortcuts: Entity<Shortcuts>,
    platform: Platform,
    search: Entity<TextField>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<Done> for ShortcutsDialog {}

impl ShortcutsDialog {
    pub fn new(
        shortcuts: Entity<Shortcuts>,
        platform: Platform,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            let words = "Search shortcuts";
            let field = TextField::new(SEARCH, words, Kind::Line, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder(words, cx);
            field
        });
        Self {
            _subscriptions: [
                cx.observe(&shortcuts, |_, _, cx| cx.notify()),
                cx.subscribe(&search, |_, _, event, cx| {
                    if *event == TextFieldEvent::Changed {
                        cx.notify();
                    }
                }),
            ],
            shortcuts,
            platform,
            search,
        }
    }

    fn draw_section(&self, section: Section<'_>, window: &Window, cx: &App) -> Div {
        let theme = cx.theme();
        let (_, line) = lines(window);
        let title = div()
            .text_size(theme.font_sizes.sm)
            .line_height(line)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.colors.foreground_muted)
            .child(section.title);
        let rows = section.rows.iter();
        let rows = div()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(radius::LG)
            .border_1()
            .border_color(theme.colors.border)
            .children(rows.map(|row| self.draw_row(row, window, cx)));
        div().flex().flex_col().gap_2().child(title).child(rows)
    }

    fn draw_row(&self, row: &Row<'_>, window: &Window, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let (line, small_line) = lines(window);
        let note = row.note.map(|note| {
            div()
                .mt(px(2.))
                .text_size(theme.font_sizes.sm)
                .line_height(small_line)
                .text_color(theme.colors.foreground_muted)
                .child(note)
        });
        let words = div()
            .flex_1()
            .min_w_0()
            .text_size(theme.font_sizes.base)
            .line_height(line)
            .text_color(theme.colors.foreground)
            .child(row.label)
            .children(note);
        let written = row.shortcut.keys.as_ref();
        let written = written.map(|keys| keys.shown(self.platform.is_mac));
        let heard = [
            row.label.to_owned(),
            written
                .as_ref()
                .map_or(NOT_SET.to_owned(), |it| it.join(" ")),
        ];
        let heard = heard.into_iter().chain(row.note.map(String::from));
        let heard = heard.collect::<Vec<_>>().join(", ");
        let keys = match written {
            Some(keys) => draw_keys(keys, window, cx),
            None => div()
                .text_size(theme.font_sizes.base)
                .line_height(line)
                .text_color(theme.colors.foreground_muted)
                .child(NOT_SET),
        };
        div()
            .named(row_name(&row.id()))
            .role(Role::Label)
            .aria_label(heard)
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(theme.colors.border)
            .child(words)
            .child(keys.self_start())
    }
}

/// The keys after each other, each in a frame of its own.
fn draw_keys(keys: Vec<String>, window: &Window, cx: &App) -> Div {
    let (_, line) = lines(window);
    let badges = keys.into_iter();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .children(badges.map(|keys| badge(keys, line, cx.theme())))
}

impl Filling for ShortcutsDialog {
    const COVERS: [f32; 2] = [0.7, 0.92];

    fn title(&self) -> SharedString {
        "Shortcuts".into()
    }

    fn search(&self) -> Option<Entity<TextField>> {
        Some(self.search.clone())
    }

    fn body(&mut self, _: Sizing, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shortcuts = self.shortcuts.read(cx);
        let sections = shortcuts.sections(self.platform, self.search.read(cx).text());
        let theme = cx.theme();
        let nothing = sections.is_empty().then(|| {
            div()
                .py_6()
                .text_center()
                .text_size(theme.font_sizes.base)
                .line_height(lines(window).0)
                .text_color(theme.colors.foreground_muted)
                .child("No results found")
        });
        let sections = sections.into_iter();
        div()
            .named(CONTENT)
            .flex()
            .flex_col()
            .gap_4()
            .children(sections.map(|section| self.draw_section(section, window, cx)))
            .children(nothing)
    }

    fn has_footer(&self) -> bool {
        false
    }
}
