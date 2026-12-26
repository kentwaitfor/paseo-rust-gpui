//! What the end of a row of tabs offers for its pane.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, Pixels, div, px};
use paseo_shortcuts::Action;
use paseo_ui::button::{Place, icon_button};
use paseo_ui::control::{Press, Tooltip};
use paseo_ui::floating;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Entry, Item, Menu, Opens};
use paseo_ui::names::Name;
use paseo_ui::theme::{ActiveTheme, icon};
use paseo_workspaces::Side;

use crate::names;
use crate::tabs::TabsEvent;

/// The space beside the buttons, within what is highlighted under a mouse.
const BESIDE: f32 = 2.;
/// After the last one, which ends where the icons in a list do.
const AFTER: f32 = 3.;
const BETWEEN: f32 = 1.;
const BUTTON: f32 = 20.;
/// What the menu for another pane takes in the row.
pub(crate) const FOR_MENU: f32 = BUTTON + 2. * BESIDE + AFTER;
/// What the button takes that hides all other panes.
pub(crate) const FOR_MAXIMIZE: f32 = BUTTON + BETWEEN;

/// What the way out of the focus mode takes, with the line after it.
pub(crate) const FOR_EXIT: f32 = BUTTON + 2. * BESIDE + 1.;

pub(crate) fn menu(cx: &mut Context<Menu<TabsEvent>>) -> Menu<TabsEvent> {
    let mut menu = Menu::new(names::SPLIT_MENU, Opens::BelowAtEnd, cx).width(px(220.));
    let item = |name: Name, label: &'static str, icon: Icon, side: Side, action: Action| {
        let color = cx.theme().colors.foreground_extra_muted;
        let item = Item::new(name, label, TabsEvent::Split(side));
        Entry::from(item.colored_icon(icon, icon::SM, color).shortcut(action))
    };
    let entries = vec![
        item(
            names::SPLIT_RIGHT,
            "Split pane right",
            Icon::Columns,
            Side::Right,
            Action::SplitRight,
        ),
        item(
            names::SPLIT_DOWN,
            "Split pane down",
            Icon::Rows,
            Side::Below,
            Action::SplitDown,
        ),
    ];
    menu.show(entries, cx);
    menu
}

/// A button that opens a menu, as high and wide as `size`.
pub(crate) fn opens_menu(
    (name, label): (Name, &'static str),
    icon: Icon,
    tooltip: Tooltip,
    size: Pixels,
    menu: &Entity<Menu<TabsEvent>>,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let color = theme.colors.foreground_extra_muted;
    let named = (name, label);
    let button = icon_button(named, icon, color, Place::Block, Sizing::Pointer, theme)
        .tooltip(tooltip.small())
        .size(size)
        .highlighted(menu.read(cx).is_open(), theme);
    let toggle = menu.clone();
    div()
        .relative()
        .child(button.on_click(Box::new(move |_, window, cx| {
            toggle.update(cx, |menu, cx| menu.toggle(window, cx));
        })))
        .child(menu.clone())
}

/// Brings back what is around the panes.
pub(crate) fn exit_focus_mode(press: Press, cx: &App) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let label = "Exit focus mode";
    let named = (names::EXIT_FOCUS_MODE, label);
    let color = theme.colors.foreground_muted;
    let tooltip = Tooltip::new(label, floating::Side::Bottom).small();
    let button = icon_button(named, Icon::X, color, Place::Block, Sizing::Pointer, theme)
        .tooltip(tooltip.shortcut(Action::ToggleFocusMode))
        .on_click(press);
    div()
        .flex_none()
        .h_full()
        .flex()
        .items_center()
        .px(px(BESIDE))
        .border_r_1()
        .border_color(theme.colors.border)
        .child(button)
}

/// `new_tab` is only here if the tabs need their whole row. `maximized` is `None` without another
/// pane, and `split` where there can be none.
pub(crate) fn pane_buttons(
    new_tab: Option<AnyElement>,
    maximized: Option<(bool, Press)>,
    split: Option<&Entity<Menu<TabsEvent>>>,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let color = theme.colors.foreground_extra_muted;
    let maximize = maximized.map(|(is_maximized, press)| {
        let (name, label, icon) = match is_maximized {
            true => (names::RESTORE_PANE, "Restore pane", Icon::Minimize),
            false => (names::MAXIMIZE_PANE, "Maximize pane", Icon::Maximize),
        };
        let named = (name, label);
        icon_button(named, icon, color, Place::Block, Sizing::Pointer, theme)
            .tooltip(Tooltip::new(label, floating::Side::Bottom).small())
            .highlighted(is_maximized, theme)
            .on_click(press)
    });
    let split = split.map(|split| {
        let label = "More actions";
        let named = (names::SPLIT_MENU_BUTTON, label);
        let tooltip = Tooltip::new(label, floating::Side::Bottom);
        opens_menu(named, Icon::Ellipsis, tooltip, px(BUTTON), split, cx)
    });
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(BETWEEN))
        .px(px(BESIDE))
        .mr(px(AFTER))
        .children(new_tab)
        .children(maximize)
        .children(split)
}
