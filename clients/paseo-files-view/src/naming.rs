//! A row in which a name is written.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, Pixels, Subscription, Window, div, px};
use paseo_files::{Edit, Kind};
use paseo_ui::file_icon::FileIcon;
use paseo_ui::font::line_height;
use paseo_ui::names::Named;
use paseo_ui::pointer::sizing;
use paseo_ui::text_field::{self, TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, radius};
use paseo_ui::tree;

use crate::names;

/// How much higher the row is, as its field has a line around it.
pub const HIGHER: Pixels = px(2.);

pub enum Said {
    Written(String),
    Cancelled,
}

pub struct Naming {
    kind: Kind,
    field: Entity<TextField>,
    _field: Subscription,
}

impl Naming {
    pub fn new<V: 'static>(
        edit: &Edit,
        window: &mut Window,
        cx: &mut Context<V>,
        hear: fn(&mut V, Said, &mut Context<V>),
    ) -> Self {
        let (kind, name) = match edit {
            Edit::Create { kind, .. } => (*kind, ""),
            Edit::Rename { kind, name, .. } => (*kind, name.as_str()),
        };
        let label = match kind {
            Kind::File => "File name",
            Kind::Folder => "Folder name",
        };
        let owner = cx.weak_entity();
        let field = cx.new(|cx| {
            let one = text_field::Kind::Line;
            let mut field = TextField::new(names::NAME, label, one, window, cx).on_key(
                move |key, window, cx| {
                    if key.key == "escape" {
                        // The owner may be drawing the field.
                        let owner = owner.clone();
                        window.defer(cx, move |_, cx| {
                            owner
                                .update(cx, |owner, cx| hear(owner, Said::Cancelled, cx))
                                .ok();
                        });
                    }
                    false
                },
            );
            field.set_placeholder(label, cx);
            field.set_text(name, window, cx);
            field.select(0..name.len(), window, cx);
            field
        });
        let heard = cx.subscribe(&field, move |owner, field, event, cx| match event {
            TextFieldEvent::Return | TextFieldEvent::Blurred => {
                let name = field.read(cx).text().to_owned();
                hear(owner, Said::Written(name), cx);
            }
            // The icon follows the name.
            TextFieldEvent::Changed => cx.notify(),
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) | TextFieldEvent::Focused => {}
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        Self {
            kind,
            field,
            _field: heard,
        }
    }

    pub fn draw<V>(&self, depth: usize, window: &Window, cx: &Context<V>) -> Div {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let icon = match (self.kind, self.field.read(cx).text()) {
            (Kind::Folder, _) => tree::chevron(false, sizing(window, cx), theme).into_any_element(),
            (Kind::File, "") => FileIcon::new("untitled", tree::ICON).into_any_element(),
            (Kind::File, name) => FileIcon::new(name, tree::ICON).into_any_element(),
        };
        let field = div()
            .flex_1()
            .min_w_0()
            .px(px(6.))
            .rounded(radius::SM)
            .border_1()
            .border_color(theme.colors.border_accent)
            .bg(theme.colors.surface2)
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(theme.colors.foreground)
            .child(self.field.clone());
        let row = div()
            .relative()
            .w_full()
            .flex()
            .items_center()
            .py(tree::ABOVE)
            .pl(tree::start(depth))
            .pr_2()
            .children(tree::guides(depth, theme));
        row.child(
            div()
                .named(names::NAME_ROW)
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(icon)
                .child(field),
        )
    }
}
