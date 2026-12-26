//! What can be done with a workspace: a menu behind three dots in its row, or a right click.

use gpui::prelude::*;
use gpui::{App, Entity, MouseButton, Pixels, Role, SharedString, div, linear_color_stop};
use gpui::{linear_gradient, px};
use paseo_shortcuts as shortcuts;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Entry, Item, Menu};
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, icon, radius};
use paseo_workspaces::{Action, Catalog, Choice, Group, ProjectKey, Workspace, WorkspaceKey};

use crate::labels::{self, Labelling};
use crate::mark::Backdrop;
use crate::names;
use crate::sizes::Sizes;

pub(crate) const PROJECT_WIDTH: Pixels = px(220.);
const OPEN_FOLDER: &str = "Open in file manager";
pub(crate) const TITLE: &str = "Workspace actions";
pub(crate) const WIDTH: Pixels = px(260.);
/// What is below the dots fades towards them.
const SCRIM: Pixels = px(48.);
const FADE: f32 = 0.55;
/// The button beside the dots, and what is between them.
const ARCHIVE: Pixels = px(18.);
const ARCHIVE_GAP: Pixels = px(8.);
/// The time ends this far beyond its place.
pub(crate) const TIME_BEYOND: Pixels = px(2.);

/// What the user can choose in the menu of a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MenuAction {
    Act(Action),
    /// Gives the workspace this label, or takes it away.
    Label(Choice),
    /// Makes the label that is written there.
    CreateLabel,
}

/// The keys work for the open workspace only, so no other shows them.
pub(crate) fn entries(
    own: &Workspace,
    is_open: bool,
    labelling: Option<&Labelling>,
    catalog: &Catalog,
    cx: &App,
) -> Vec<Entry<MenuAction>> {
    let entry = |action| {
        let (name, label, drawing) = match action {
            Action::CopyPath => ("copy-path", "Copy path", Icon::Copy),
            Action::CopyBranch => ("copy-branch-name", "Copy branch name", Icon::Copy),
            Action::Rename => ("rename", "Rename workspace", Icon::Pencil),
            Action::MarkRead => ("mark-as-read", "Mark as read", Icon::CircleCheck),
            Action::MarkUnread => ("mark-as-unread", "Mark as unread", Icon::Circle),
            Action::Pin => ("pin", "Pin to top", Icon::Pin),
            Action::Unpin => ("pin", "Unpin", Icon::PinOff),
            Action::OpenFolder => ("open-folder", OPEN_FOLDER, Icon::FolderOpen),
            Action::Select => ("select", "Select", Icon::SquareCheckBig),
            Action::Archive => ("archive", "Archive", Icon::Archive),
        };
        let item = Item::new(
            names::menu_item(name, &own.key),
            label,
            MenuAction::Act(action),
        );
        let item = item.icon_of(drawing, icon::SM);
        match action == Action::Archive && is_open {
            true => item.shortcut(shortcuts::Action::ArchiveWorkspace).into(),
            false => item.into(),
        }
    };
    let is_last = |action: &Action| {
        matches!(
            action,
            Action::OpenFolder | Action::Select | Action::Archive
        )
    };
    let (last, first): (Vec<_>, Vec<_>) = own.actions().into_iter().partition(is_last);
    let labels = labels::entry(own, labelling, catalog, cx);
    let first = first.into_iter().map(entry).chain([labels]);
    first.chain(last.into_iter().map(entry)).collect()
}

/// The three dots.
pub(crate) struct Kebab {
    /// Archives with one press. Only for a mouse, because a finger could miss the dots.
    pub(crate) archive: Option<Press>,
    pub(crate) press: Press,
    /// The menu, if it belongs to this row now.
    pub(crate) menu: Option<Entity<Menu<MenuAction>>>,
}

impl Kebab {
    pub(crate) fn draw(self, key: &WorkspaceKey, sizes: Sizes, theme: &Theme) -> Control {
        let name = names::kebab(key);
        let own = SharedString::from(name.as_str().to_owned());
        let size = match sizes.is_touch() {
            true => px(32.),
            false => px(18.),
        };
        let (hovered, bright) = (theme.colors.interaction_highlight, theme.colors.foreground);
        let press = self.press;
        let button = div()
            .group(own.clone())
            .named(name.clone())
            .role(Role::Button)
            .aria_label(TITLE)
            .relative()
            .flex_none()
            .size(size)
            // The middle of the dots is where those of the other icons at the end are.
            .mr(px(2.) - size / 2.)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::BASE)
            .hover(move |button| button.bg(hovered))
            // The row behind it would open the workspace.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                press(event, window, cx);
            })
            .child(
                Icon::EllipsisVertical
                    .draw(sizes.small_icon(), sizes.sizing)
                    .text_color(theme.colors.foreground_muted)
                    .group_hover(own, move |icon| icon.text_color(bright)),
            )
            .children(self.menu);
        Control::new(name, button, Ring::Around(radius::BASE))
    }
}

/// The button to archive it, left of the dots.
pub(crate) fn archive_button(
    press: Press,
    key: &WorkspaceKey,
    sizes: Sizes,
    theme: &Theme,
) -> Control {
    let name = names::archive_button(key);
    let own = SharedString::from(name.as_str().to_owned());
    let (hovered, bright) = (theme.colors.interaction_highlight, theme.colors.foreground);
    let button = div()
        .group(own.clone())
        .named(name.clone())
        .role(Role::Button)
        .aria_label("Archive workspace")
        .flex_none()
        .size(ARCHIVE)
        .mr(ARCHIVE_GAP)
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::BASE)
        .hover(move |button| button.bg(hovered))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            press(event, window, cx);
        })
        .child(
            Icon::Archive
                .draw(sizes.small_icon(), sizes.sizing)
                .text_color(theme.colors.foreground_muted)
                .group_hover(own, move |icon| icon.text_color(bright)),
        );
    Control::new(name, button, Ring::Around(radius::BASE))
}

/// Lets what is below the dots fade into the row, which is under a mouse then. It also covers what
/// is below the button to archive it, if that is there.
pub(crate) fn scrim(
    backdrop: &Backdrop,
    has_button: bool,
    sizes: Sizes,
    theme: &Theme,
) -> impl IntoElement {
    let colors = &theme.colors;
    let covered = match has_button {
        true => SCRIM + ARCHIVE + ARCHIVE_GAP,
        false => SCRIM,
    };
    let width = covered + TIME_BEYOND;
    let fade = move |color: paseo_ui::color::Color| {
        let end = covered * FADE / width;
        let start = linear_color_stop(color.alpha(0.), 0.);
        linear_gradient(90., start, linear_color_stop(color, end))
    };
    let (rest, pressed) = match backdrop.is_selected {
        true => (colors.surface_sidebar_selected, None),
        false => (
            colors.surface_sidebar_hover,
            Some(colors.surface_sidebar_selected),
        ),
    };
    let item = backdrop.item.clone();
    div()
        .named(names::SCRIM)
        .absolute()
        .top_0()
        .h(sizes.title_line())
        .right(-TIME_BEYOND)
        .w(width)
        .bg(fade(rest))
        .when_some(pressed, |scrim, pressed| {
            scrim.group_active(item, move |scrim| scrim.bg(fade(pressed)))
        })
}

pub(crate) fn new(cx: &mut App) -> Entity<Menu<MenuAction>> {
    cx.new(|cx| {
        Menu::new(names::ACTIONS, paseo_ui::menu::Opens::BelowAtEnd, cx)
            .width(WIDTH)
            .sheet_on_phones(Some(TITLE.into()))
    })
}

/// What the user can do with a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProjectAction {
    OpenSettings,
    OpenWindow,
    OpenFolder,
    Remove,
}

/// A window can open only if the app `has_windows`.
pub(crate) fn project_entries(
    key: &ProjectKey,
    group: &Group,
    has_windows: bool,
) -> Vec<Entry<ProjectAction>> {
    let settings = group.homes.first().map(|_| {
        let name = names::open_project_settings(key);
        let item = Item::new(name, "Open project settings", ProjectAction::OpenSettings);
        item.icon_of(Icon::Settings, icon::SM).into()
    });
    let window = group.near_folder.as_ref().filter(|_| has_windows);
    let window = window.map(|_| {
        let name = names::open_project_window(key);
        let item = Item::new(name, "Open in new window", ProjectAction::OpenWindow);
        item.icon_of(Icon::ExternalLink, icon::SM).into()
    });
    let open = group.near_folder.as_ref().map(|_| {
        let name = names::open_project_folder(key);
        let item = Item::new(name, OPEN_FOLDER, ProjectAction::OpenFolder);
        item.icon_of(Icon::FolderOpen, icon::SM).into()
    });
    let name = names::remove_project(key);
    let item = Item::new(name, "Remove project", ProjectAction::Remove);
    let item = item.icon_of(Icon::Trash, icon::SM);
    let remove = match group.is_removing {
        true => item.pending("Removing...").into(),
        false => item.into(),
    };
    let first = settings.into_iter().chain(window).chain(open);
    first.chain([remove]).collect()
}

/// Only at the mouse.
pub(crate) fn new_of_project(cx: &mut App) -> Entity<Menu<ProjectAction>> {
    cx.new(|cx| {
        Menu::new(names::ACTIONS, paseo_ui::menu::Opens::BelowAtEnd, cx).width(PROJECT_WIDTH)
    })
}
