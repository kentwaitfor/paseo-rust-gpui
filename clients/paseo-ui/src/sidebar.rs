//! The sidebar around its list of workspaces. The list itself comes from outside, and most of the
//! buttons wait for what they open.

use gpui::prelude::*;
use gpui::{
    AnyView, App, Background, Div, Role, Stateful, div, linear_color_stop, linear_gradient, px, svg,
};
use paseo_shortcuts::Action;

use crate::button::{Place, header_button, icon_button};
use crate::control::{Control, Press, Ring, Tooltip};
use crate::floating::Side;
use crate::grab::moves_window;
use crate::icon::Icon;
use crate::layout::{Layout, Sizing, ToggleOwner};
use crate::names::{self, Name, Named};
use crate::shortcut::Shortcut;
use crate::shortcuts::{self, KeyHint};
use crate::theme::{ActiveTheme, Theme, icon, radius};
use crate::toast;

/// What opens a menu there, with its menu. Until it comes there is a button that does nothing.
#[derive(Clone, Default)]
pub struct Menus {
    /// The help, in the footer of a wide sidebar.
    pub help: Option<AnyView>,
    /// The rest of the footer, in the bar over a phone's list.
    pub more: Option<AnyView>,
}

/// The row for the usage, over the footer or over the list of a phone.
#[derive(Clone, Default)]
pub(crate) enum UsageRow {
    /// There is a button in its place.
    Hidden,
    /// Only its name.
    #[default]
    Plain,
    /// As the app draws it.
    Drawn(AnyView),
}

impl UsageRow {
    const fn is_shown(&self) -> bool {
        !matches!(self, Self::Hidden)
    }

    fn draw(self, sizing: Sizing, press: Press, theme: &Theme) -> Option<gpui::AnyElement> {
        match self {
            Self::Hidden => None,
            Self::Plain => Some(usage(sizing, press, theme).into_any_element()),
            Self::Drawn(row) => Some(row.into_any_element()),
        }
    }
}

/// What comes from outside.
pub(crate) struct Contents<'a> {
    pub(crate) list: Option<AnyView>,
    /// What the app has to say, over the footer.
    pub(crate) callout: Option<AnyView>,
    pub(crate) menus: &'a Menus,
    pub(crate) usage: UsageRow,
}

const LOCKUP: &[u8] = include_bytes!("../assets/lockup.svg");

/// Of the bar over the end of a phone's list, without what the system covers.
pub(crate) const FLOATING_BAR_HEIGHT: f32 = 108.;
/// Of that bar, its buttons and what is below them.
const FLOATING_BUTTONS: f32 = 60.;

/// What the buttons do that every sidebar has.
pub(crate) struct Presses {
    pub(crate) new_workspace: Press,
    pub(crate) settings: Press,
    pub(crate) usage: Press,
}

/// Beside the main area, or over it in a wide window.
pub(crate) fn wide(
    layout: &Layout,
    contents: Contents<'_>,
    toggle: Press,
    presses: Presses,
    cx: &App,
) -> Div {
    let Contents {
        list,
        callout,
        menus,
        usage,
    } = contents;
    let theme = cx.theme();
    let insets = layout.sidebar.region.insets;
    div()
        .size_full()
        .flex()
        .flex_col()
        .pt(px(insets.top))
        .pb(px(insets.bottom))
        .pl(px(insets.left))
        .pr(px(insets.right))
        .bg(theme.colors.surface_sidebar)
        .when(layout.spine.is_none(), |sidebar| {
            sidebar.border_r_1().border_color(theme.colors.border)
        })
        .child(top_line(layout, toggle, presses.new_workspace, theme))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(div().size_full().overflow_hidden().child(list.map_or_else(
                    || {
                        div()
                            .pt(px(10.))
                            .child(workspaces_header(Sizing::Pointer, theme))
                            .into_any_element()
                    },
                    IntoElement::into_any_element,
                )))
                .child(toast::over_list(0., cx)),
        )
        .children(callout.map(|callout| div().flex_none().w_full().child(callout)))
        .child(footer(
            layout,
            menus,
            usage,
            (presses.settings, presses.usage),
            theme,
        ))
}

/// The sidebar of a phone, or of a window as narrow as one. It keeps clear of what the window has
/// `above`.
pub(crate) fn compact(
    layout: &Layout,
    list: Option<AnyView>,
    menus: &Menus,
    above: f32,
    top: impl FnOnce() -> Div,
    presses: Presses,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let insets = layout.sidebar.region.insets;
    let content = list.map_or_else(
        || {
            div()
                .child(top())
                .child(workspaces_header(Sizing::Touch, theme))
                .into_any_element()
        },
        IntoElement::into_any_element,
    );
    div()
        .size_full()
        .relative()
        .pt(px(insets.top + above))
        .bg(theme.colors.surface_sidebar)
        .child(div().size_full().overflow_hidden().child(content))
        .child(toast::over_list(FLOATING_BUTTONS + insets.bottom, cx))
        // The list fades below its buttons, and so does a message over the end of the list.
        .child(floating_bar(insets.bottom, presses, menus, theme))
}

/// What a phone has over the list of workspaces. It scrolls away with it.
pub(crate) fn top_of_list(
    layout: &Layout,
    usage: (UsageRow, Press),
    has_mouse: bool,
    close: Press,
    display: Press,
    is_display_open: bool,
    theme: &Theme,
) -> Div {
    let inset = layout.sidebar.region.insets.right;
    div()
        .w_full()
        .flex_none()
        .child(div().pt_2().mb(px(2.)).child(logo_line(
            (inset, has_mouse),
            close,
            display,
            is_display_open,
            theme,
        )))
        .children({
            let (row, press) = usage;
            let row = row.draw(Sizing::Touch, press, theme);
            row.map(|row| div().px_2().pt_1().pb(px(2.)).child(row))
        })
}

/// Opens or closes the sidebar, in a wide window.
pub(crate) fn toggle(
    open: bool,
    dim: bool,
    sizing: Sizing,
    side: Side,
    press: Press,
    theme: &Theme,
) -> Control {
    let color = if dim {
        theme.colors.foreground_extra_muted
    } else {
        theme.colors.foreground_muted
    };
    let button = header_button((names::MENU_BUTTON, menu_label(open)), sizing, theme)
        .aria_expanded(open)
        .on_click(press)
        .child(
            Icon::PanelLeft
                .draw(Place::Header.glyph(sizing), sizing)
                .text_color(color),
        );
    Control::new(names::MENU_BUTTON, button, Ring::Inside(radius::MD)).tooltip(toggle_tooltip(side))
}

/// On Linux, Paseo writes another key here than the one that works.
fn toggle_tooltip(side: Side) -> Tooltip {
    Tooltip::new("Toggle sidebar", side)
        .shortcut(Shortcut::new("B", "."))
        .at_once()
}

/// Opens the sidebar on a phone. Its three lines are Paseo's own.
pub(crate) fn compact_toggle(open: bool, press: Press, theme: &Theme) -> Control {
    let line = |width| {
        div()
            .w(px(width))
            .h(px(1.5))
            .rounded(radius::FULL)
            .bg(theme.colors.foreground_muted)
    };
    let button = header_button((names::MENU_BUTTON, menu_label(open)), Sizing::Touch, theme)
        .aria_expanded(open)
        .on_click(press)
        .rounded(radius::FULL)
        .child(
            div()
                .w(px(16.))
                .h(px(12.))
                .flex()
                .flex_col()
                .justify_between()
                .children([line(16.), line(16.), line(8.)]),
        );
    Control::new(names::MENU_BUTTON, button, Ring::Inside(radius::FULL))
        .tooltip(toggle_tooltip(Side::Right))
}

const fn menu_label(open: bool) -> &'static str {
    if open { "Close menu" } else { "Open menu" }
}

fn top_line(layout: &Layout, press: Press, new: Press, theme: &Theme) -> Div {
    let sizing = layout.sizing;
    let action = |(name, label): (Name, _), icon, key| {
        let color = theme.colors.foreground_muted;
        let tooltip = Tooltip::new(label, Side::Bottom).shortcut(key);
        icon_button((name, label), icon, color, Place::Header, sizing, theme).tooltip(tooltip)
    };
    let beyond_icon = (Place::Header.size(sizing) - Place::Header.glyph(sizing)) / 2.;
    // The middles of the last icons of all rows are on one line.
    let to_edge = px(22.) - Place::Header.size(sizing) / 2.;
    moves_window(div())
        .h(px(sizing.bar()))
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .pl_4()
        .pr(to_edge)
        .border_b_1()
        .child(
            div().when(layout.toggle_owner != ToggleOwner::Window, |place| {
                place.child(toggle(true, true, sizing, Side::Bottom, press, theme).ml(-beyond_icon))
            }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .child(
                    action(
                        (names::SIDEBAR_SEARCH, "Search"),
                        Icon::Search,
                        Action::ToggleCommandCenter,
                    )
                    .on_click(runs(Action::ToggleCommandCenter)),
                )
                .child(
                    action(
                        (names::SIDEBAR_NEW_WORKSPACE, "New workspace"),
                        Icon::Plus,
                        Action::NewWorkspace,
                    )
                    .on_click(new),
                ),
        )
}

fn workspaces_header(sizing: Sizing, theme: &Theme) -> Div {
    let header = div()
        .flex()
        .flex_none()
        .justify_between()
        .pl_4()
        .text_size(theme.font_sizes.sm)
        .line_height(px(16.))
        .text_color(theme.colors.foreground_muted)
        .child("Workspaces");
    let row = match sizing {
        Sizing::Touch => header.h(px(36.)).items_end().pb_1(),
        Sizing::Pointer => {
            let label = "Display preferences";
            let button = icon_button(
                (names::SIDEBAR_DISPLAY, label),
                Icon::Sliders,
                theme.colors.foreground_muted,
                Place::Section,
                sizing,
                theme,
            );
            let button = button.tooltip(Tooltip::new(label, Side::Bottom));
            header.h(px(32.)).items_center().pr_2().child(button)
        }
    };
    div().child(row.named(names::SIDEBAR_WORKSPACES))
}

fn usage(sizing: Sizing, press: Press, theme: &Theme) -> Div {
    let (height, glyph) = match sizing {
        Sizing::Touch => (px(44.), icon::TOUCH_MD),
        Sizing::Pointer => (px(28.), icon::SM),
    };
    let foreground = theme.colors.foreground;
    let (hovered, pressed) = (
        theme.colors.surface_sidebar_hover,
        theme.colors.surface_sidebar_selected,
    );
    let muted = theme.colors.foreground_muted;
    let row = div()
        .group("usage")
        .named(names::SIDEBAR_USAGE)
        .role(Role::Button)
        .aria_label("Usage")
        .w_full()
        .h(height)
        .px_2()
        .flex()
        .items_center()
        .gap_2()
        .rounded(radius::LG)
        .text_size(theme.font_sizes.base)
        .text_color(muted)
        .hover(move |row| row.bg(hovered).text_color(foreground))
        .active(move |row| row.bg(pressed))
        .child(
            Icon::CircleGauge
                .draw(glyph, sizing)
                .text_color(muted)
                .group_hover("usage", move |icon| icon.text_color(foreground)),
        )
        .child("Usage");
    let row = Control::new(names::SIDEBAR_USAGE, row, Ring::Around(radius::LG)).on_click(press);
    // As in the original, this cuts off almost all of the ring.
    div().overflow_hidden().child(row)
}

/// A press does the same as the keys.
fn runs(action: Action) -> Press {
    Box::new(move |_, window, cx| {
        shortcuts::run(action, window, cx);
    })
}

/// The buttons of the footer, in their order.
const FOOTER: [(Name, &str, Icon, Option<Action>); 7] = [
    (
        names::SIDEBAR_ADD_PROJECT,
        "Add project",
        Icon::FolderPlus,
        Some(Action::OpenProject),
    ),
    (names::SIDEBAR_USAGE_ICON, "Usage", Icon::CircleGauge, None),
    (names::SIDEBAR_HOSTS, "Hosts", Icon::Server, None),
    (
        names::SIDEBAR_SCHEDULES,
        "Schedules",
        Icon::CalendarClock,
        None,
    ),
    (names::SIDEBAR_ARCHIVED, "Archived", Icon::Archive, None),
    (
        names::SIDEBAR_HELP,
        "Help and support",
        Icon::CircleQuestionMark,
        None,
    ),
    (
        names::SIDEBAR_SETTINGS,
        "Settings",
        Icon::Settings,
        Some(Action::ToggleSettings),
    ),
];

/// The usage has a button there only if it has no row above.
///
/// They need 184 points, or 212 with that button, and the sidebar is at least 200 wide. If they don't
/// fit, also with a finger's larger ones or with those of plugins, Paseo puts some in a menu.
fn footer(
    layout: &Layout,
    menus: &Menus,
    usage: UsageRow,
    (settings, press_usage): (Press, Press),
    theme: &Theme,
) -> Div {
    let sizing = layout.sizing;
    let has_usage = usage.is_shown();
    let mut settings = Some(settings);
    let (mut icon_usage, row_usage) = if has_usage {
        (None, usage.draw(sizing, press_usage, theme))
    } else {
        (Some(press_usage), None)
    };
    let shown = FOOTER
        .into_iter()
        .filter(|(name, ..)| !has_usage || *name != names::SIDEBAR_USAGE_ICON);
    let mut buttons = shown.map(|(name, label, icon, key)| {
        if let Some(help) = menus.help.as_ref().filter(|_| name == names::SIDEBAR_HELP) {
            return help.clone().into_any_element();
        }
        let color = theme.colors.foreground_muted;
        let tooltip = Tooltip {
            shortcut: key.map(KeyHint::Of),
            ..Tooltip::new(label, Side::Top)
        };
        let press = if name == names::SIDEBAR_ADD_PROJECT {
            Some(runs(Action::OpenProject))
        } else if name == names::SIDEBAR_ARCHIVED {
            Some(runs(Action::ShowArchived))
        } else if name == names::SIDEBAR_SETTINGS {
            settings.take()
        } else if name == names::SIDEBAR_USAGE_ICON {
            icon_usage.take()
        } else {
            None
        };
        let button = icon_button((name, label), icon, color, Place::Footer, sizing, theme);
        let button = button.tooltip(tooltip);
        match press {
            Some(press) => button.on_click(press).into_any_element(),
            None => button.into_any_element(),
        }
    });
    let line = div()
        .flex()
        .items_center()
        .px_2()
        .py(px(6.))
        .children(buttons.by_ref().take(if has_usage { 4 } else { 5 }))
        .child(div().flex_1())
        .children(buttons);
    div().child(
        div()
            .named(names::SIDEBAR_FOOTER)
            .border_t_1()
            .when_some(row_usage, |footer, usage| {
                let row = div().px_2().py(px(6.)).child(usage);
                footer.child(row).child(div().h(px(1.)))
            })
            .child(line.named(names::SIDEBAR_FOOTER_LINE)),
    )
}

fn logo_line(
    (inset, has_mouse): (f32, bool),
    close: Press,
    display: Press,
    is_display_open: bool,
    theme: &Theme,
) -> Div {
    let button = |named, icon| floating_button(named, icon, theme);
    div()
        .h(px(48.))
        .flex()
        .items_center()
        .justify_between()
        .pl_4()
        .pr(px(16. + inset))
        .child(
            div()
                .named(names::SIDEBAR_LOGO)
                // The drawing has some room around it. This puts its line on the edge of the rest.
                .ml(px(-1.0625))
                .child(
                    svg()
                        .data(LOCKUP)
                        .w(px(88.61))
                        .h(px(22.))
                        .text_color(theme.colors.foreground),
                ),
        )
        .child(
            capsule(theme)
                .named(names::SIDEBAR_TOP_CAPSULE)
                .child(
                    button(
                        (names::SIDEBAR_DISPLAY, "Display preferences"),
                        Icon::ListFilter,
                    )
                    .highlighted(is_display_open, theme)
                    .on_click(display),
                )
                .child(button((names::SIDEBAR_HOSTS, "Hosts"), Icon::Server))
                .when(has_mouse, |capsule| {
                    capsule.child(
                        button((names::SIDEBAR_CLOSE, "Close sidebar"), Icon::X).on_click(close),
                    )
                }),
        )
}

/// Lies over the end of the list, which fades below it.
fn floating_bar(inset: f32, presses: Presses, menus: &Menus, theme: &Theme) -> Stateful<Div> {
    let button = |named, icon| floating_button(named, icon, theme);
    let bright = theme.colors.accent_bright;
    let new_workspace = div()
        .named(names::SIDEBAR_NEW_WORKSPACE)
        .role(Role::Button)
        .aria_label("New workspace")
        .size(px(48.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::FULL)
        .bg(theme.colors.accent)
        .active(move |button| button.bg(bright))
        .child(
            Icon::Plus
                .draw(icon::TOUCH_LG, Sizing::Touch)
                .text_color(theme.colors.accent_foreground),
        );
    let ring = Ring::Around(radius::FULL);
    let new_workspace = Control::new(names::SIDEBAR_NEW_WORKSPACE, new_workspace, ring)
        .on_click(presses.new_workspace);
    div()
        .named(names::SIDEBAR_FLOATING_BAR)
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(FLOATING_BAR_HEIGHT + inset))
        .child(div().absolute().size_full().opacity(0.7).bg(fade_up(theme)))
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(12. + inset))
                .px_4()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    capsule(theme)
                        .child(
                            button((names::SIDEBAR_SEARCH, "Search"), Icon::Search)
                                .on_click(runs(Action::ToggleCommandCenter)),
                        )
                        .child(
                            button((names::SIDEBAR_SETTINGS, "Settings"), Icon::Settings)
                                .on_click(presses.settings),
                        )
                        .child(menus.more.clone().map_or_else(
                            || {
                                let named = (names::SIDEBAR_MORE, "More");
                                button(named, Icon::Ellipsis).into_any_element()
                            },
                            IntoElement::into_any_element,
                        )),
                )
                .child(new_workspace),
        )
}

fn fade_up(theme: &Theme) -> Background {
    let color = theme.colors.surface_sidebar;
    linear_gradient(
        0.,
        linear_color_stop(color, 0.3),
        linear_color_stop(color.alpha(0.), 1.),
    )
}

fn floating_button(named: (Name, &'static str), icon: Icon, theme: &Theme) -> Control {
    let color = theme.colors.foreground;
    icon_button(named, icon, color, Place::Capsule, Sizing::Touch, theme)
}

/// A round bar with buttons in it.
fn capsule(theme: &Theme) -> Div {
    div()
        .h(px(48.))
        .px(px(3.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(radius::FULL)
        .bg(theme.colors.surface2)
        .border_1()
        .border_color(theme.colors.border_accent)
}
