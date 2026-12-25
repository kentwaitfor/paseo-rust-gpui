//! The button that adds something to a message, with its menu.

use gpui::prelude::*;
use gpui::{App, Context, Entity, Role, div, px};
use paseo_git_actions::Forge;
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
    /// Issues and pull requests, from a list of its own.
    References,
    Files,
}

pub(crate) fn menu(cx: &mut Context<Menu<Wanted>>) -> Menu<Wanted> {
    let mut menu = Menu::new(names::ATTACH_MENU, Opens::Above, cx)
        .distance(px(8.))
        .least_width(px(220.))
        .sheet_on_phones(Some(LABEL.into()));
    fill(&mut menu, &Forge::default(), cx);
    menu
}

/// The mark of where the repository is hosted.
const fn mark(forge: &Forge) -> Icon {
    match forge {
        Forge::GitHub => Icon::GitHub,
        Forge::GitLab => Icon::GitLab,
        Forge::Gitea => Icon::Gitea,
        Forge::Forgejo => Icon::Forgejo,
        Forge::Codeberg => Icon::Codeberg,
        Forge::Other(_) => Icon::GitPullRequest,
    }
}

/// Shows what can be added when the repository is hosted there.
pub(crate) fn fill(menu: &mut Menu<Wanted>, forge: &Forge, cx: &mut Context<Menu<Wanted>>) {
    let picture = Item::new(names::ADD_PICTURE, "Add image", Wanted::Pictures).icon(Icon::Image);
    let copied = cfg!(target_os = "ios").then(|| {
        let item = Item::new(names::PASTE_PICTURE, "Paste image", Wanted::Copied);
        item.icon(Icon::ClipboardPaste).into()
    });
    let label = format!("Add issue or {}", forge.noun());
    let reference = Item::new(names::ADD_REFERENCE, label, Wanted::References).icon(mark(forge));
    let file = Item::new(names::ADD_FILE, "Upload file", Wanted::Files).icon(Icon::Paperclip);
    let entries = [picture.into()].into_iter().chain(copied);
    let entries = entries.chain([reference.into(), file.into()]);
    menu.show(entries.collect(), cx);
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
