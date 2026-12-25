//! The button that adds something to a message, with its menu.

use gpui::prelude::*;
use gpui::{App, Context, Entity, Role, div, px};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Item, Menu, Opens};
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, radius};

use crate::controls::tooltip;
use crate::names;
use crate::sizes::Sizes;

const LABEL: &str = "Add attachment";

/// What the user can add.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    Pictures,
    /// What was copied. Only the phone app has this, because it has no keys for it.
    Copied,
    Files,
}

pub(crate) fn menu(cx: &mut Context<Menu<Wanted>>) -> Menu<Wanted> {
    let mut menu = Menu::new(names::ATTACH_MENU, Opens::Above, cx)
        .distance(px(8.))
        .least_width(px(220.))
        .sheet_on_phones(Some(LABEL.into()));
    let picture = Item::new(names::ADD_PICTURE, "Add image", Wanted::Pictures).icon(Icon::Image);
    let copied = cfg!(target_os = "ios").then(|| {
        let item = Item::new(names::PASTE_PICTURE, "Paste image", Wanted::Copied);
        item.icon(Icon::ClipboardPaste).into()
    });
    // Paseo has issues and pull requests in between.
    let file = Item::new(names::ADD_FILE, "Upload file", Wanted::Files).icon(Icon::Paperclip);
    let entries = [picture.into()].into_iter().chain(copied);
    menu.show(entries.chain([file.into()]).collect(), cx);
    menu
}

pub(crate) fn button(
    menu: &Entity<Menu<Wanted>>,
    is_connected: bool,
    sizes: Sizes,
    cx: &App,
) -> Control {
    let colors = &cx.theme().colors;
    let (over, near) = (colors.surface2, colors.foreground);
    let far = match sizes.sizing {
        Sizing::Touch => near,
        Sizing::Pointer => colors.foreground_muted,
    };
    let group = "attach";
    let plus = Icon::Plus.draw(sizes.glyph, sizes.sizing);
    let button = div()
        .named(names::ATTACH)
        .group(group)
        .role(Role::Button)
        .aria_label(LABEL)
        .relative()
        .flex_none()
        .mr(sizes.after_first)
        .size(sizes.disc)
        .rounded(radius::FULL)
        .flex()
        .items_center()
        .justify_center()
        .when(is_connected, |button| {
            button
                .hover(move |style| style.bg(over))
                .active(move |style| style.bg(over))
        })
        .child(
            plus.text_color(far)
                .group_hover(group, move |style| style.text_color(near)),
        )
        .child(menu.clone());
    let menu = menu.clone();
    let press: Press = Box::new(move |_, window, cx| {
        menu.update(cx, |menu, cx| menu.toggle(window, cx));
    });
    Control::new(names::ATTACH, button, Ring::Around(radius::FULL))
        .tooltip(tooltip(LABEL))
        .disabled(!is_connected)
        .on_click(press)
}
