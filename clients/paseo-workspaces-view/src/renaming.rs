//! A field in place of the title of a row.

use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Subscription, Window, div, px};
use paseo_ui::names::Named;
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, radius};
use paseo_workspaces::{Renaming, Workspace, Written};

use crate::names;
use crate::sizes::Sizes;

/// What the user wants of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Settled {
    /// The title stays as it is.
    Close,
    Save(String),
}

pub(crate) struct TitleField {
    renaming: Renaming,
    /// As the daemon told last.
    title: Option<String>,
    field: Entity<TextField>,
    _heard: Subscription,
}

impl EventEmitter<Settled> for TitleField {}

impl TitleField {
    /// It takes the keyboard, with all of the title selected.
    pub(crate) fn new(own: &Workspace, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let now = own.own_title().to_owned();
        let view = cx.weak_entity();
        let field = cx.new(|cx| {
            let name = names::rename_field(&own.key);
            let mut field = TextField::new(name, "Rename workspace", Kind::Line, window, cx)
                .clear_placeholder()
                .on_key(move |key, _, cx| {
                    let is_escape = key.key == "escape";
                    if is_escape {
                        // It is there as long as its field is.
                        let _ = view.update(cx, |_, cx| cx.emit(Settled::Close));
                    }
                    is_escape
                });
            field.set_placeholder(own.name.clone(), cx);
            field.set_text(&now, window, cx);
            field.select(0..now.len(), window, cx);
            field.focus(window, cx);
            field
        });
        Self {
            _heard: cx.subscribe_in(&field, window, Self::hear),
            renaming: Renaming::new(now),
            title: own.title.clone(),
            field,
        }
    }

    fn hear(
        &mut self,
        _: &Entity<TextField>,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextFieldEvent::Return => {
                self.commit(cx);
                window.blur(cx);
            }
            TextFieldEvent::Blurred => self.commit(cx),
            _ => {}
        }
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().to_owned();
        let settled = match self.renaming.commit(&text, self.title.as_deref()) {
            // Return has done it already.
            None => return,
            Some(Written::Same) => Settled::Close,
            Some(Written::Save(title)) => {
                self.field
                    .update(cx, |field, cx| field.set_disabled(true, cx));
                Settled::Save(title)
            }
        };
        cx.emit(settled);
    }

    /// The daemon agreed to this title. True if the row can show it.
    pub(crate) fn accept(&mut self, title: Option<String>) -> bool {
        self.renaming.accept(title);
        self.renaming.follow(self.title.as_deref())
    }

    /// Hears how the workspace is now. True if the row can show its title again.
    pub(crate) fn follow(&mut self, own: &Workspace) -> bool {
        self.title.clone_from(&own.title);
        self.renaming.follow(self.title.as_deref())
    }
}

impl Render for TitleField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = Sizes::new(window, cx).title_line();
        let theme = cx.theme();
        // It is around the place of the title, so nothing moves.
        let outline = div()
            .absolute()
            .top(px(-3.))
            .bottom(px(-3.))
            .left(px(-3.))
            .right(px(-3.))
            .rounded(radius::SM + px(3.))
            .border_1()
            .border_color(theme.colors.accent);
        div()
            .named(names::TITLE_PLACE)
            .relative()
            .w_full()
            .h(line)
            .text_size(theme.font_sizes.base)
            .line_height(line)
            .text_color(theme.colors.foreground)
            .child(outline)
            .child(self.field.clone())
    }
}
