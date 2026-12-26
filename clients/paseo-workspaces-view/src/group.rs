//! The header of a group, and the small links in it.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, FontWeight, MouseButton, MouseDownEvent, Pixels, Role, SharedString, div,
    px,
};
use paseo_ui::control::{Control, Press, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::loader::spinner_of;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, Theme, radius};
use paseo_workspaces::{Group, GroupKey};

use crate::lifted;
use crate::mark::{self, Backdrop};
use crate::names;
use crate::row::Heard;
use crate::sizes::{END, Item, PADDING, Sizes};

/// Between the parts of a header.
const HEADER_GAP: Pixels = px(8.);

/// `None` for a group without a name. `add` starts a new workspace in it.
pub(crate) fn header(
    group: &Group,
    fold: Press,
    add: Press,
    menu: Option<Heard<MouseDownEvent>>,
    is_dragged: bool,
    sizes: Sizes,
    cx: &App,
) -> Option<Control> {
    let theme = cx.theme();
    let title = group.title.as_ref()?;
    let name = names::group_header(&group.key);
    let backdrop = Backdrop::of_item(name.as_str().to_owned().into(), is_dragged);
    let tells_state = matches!(group.key, GroupKey::State(_));
    let is_open = !group.is_folded;
    let (hovered, pressed) = (
        theme.colors.surface_sidebar_hover,
        theme.colors.surface_sidebar_selected,
    );
    // A finger's button is large, so the chevron of a project goes to its name.
    let is_inline = sizes.is_touch() && !tells_state;
    let label = match tells_state {
        true => format!("{title} group"),
        false => title.clone(),
    };
    let text = div()
        .min_w_0()
        .truncate()
        .child(SharedString::from(title.clone()));
    let element = div()
        .group(backdrop.item.clone())
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .aria_expanded(is_open)
        .flex_none()
        .min_h(sizes.height(Item::Group))
        .mb(sizes.gap())
        .pl(PADDING)
        .pr(END)
        .flex()
        .items_center()
        .gap(HEADER_GAP)
        .rounded(radius::LG)
        .text_size(sizes.group_text())
        .line_height(sizes.line())
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.colors.foreground_muted)
        .map(|header| match is_dragged {
            true => header
                .relative()
                .border_1()
                .border_color(gpui::transparent_black())
                .child(lifted::behind(lifted::beyond_group(), theme)),
            false => header
                .hover(move |header| header.bg(hovered))
                .active(move |header| header.bg(pressed)),
        })
        .on_click(fold)
        .when_some(menu, |header, menu| {
            header.on_mouse_down(MouseButton::Right, menu)
        })
        .children(is_dragged.then(|| div().ml(lifted::beyond_group()).mr(-HEADER_GAP)))
        .children(leading(group, title, &backdrop, sizes, theme))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(text)
                .when(is_inline, |place| {
                    place.child(inline_chevron(&group.key, is_open, sizes, theme))
                }),
        )
        .when(group.can_add || !is_inline, |header| {
            let button = || add_button(&group.key, title, add, &backdrop, sizes, theme);
            header.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .children(group.can_add.then(button))
                    .children((!is_inline).then(|| chevron(is_open, sizes, theme))),
            )
        })
        .children(is_dragged.then(|| div().mr(lifted::beyond_group()).ml(-HEADER_GAP)));
    Some(Control::new(name, element, Ring::Around(radius::LG)))
}

fn leading(
    group: &Group,
    title: &str,
    backdrop: &Backdrop,
    sizes: Sizes,
    theme: &Theme,
) -> Option<AnyElement> {
    let slot = |drawing: gpui::Svg| {
        div()
            .size(sizes.icon())
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(drawing)
            .into_any_element()
    };
    match &group.key {
        GroupKey::NoProject => Some(slot(
            Icon::NoProject
                .draw(sizes.icon(), sizes.sizing)
                .text_color(theme.colors.foreground_muted),
        )),
        GroupKey::Project(_) if group.is_removing => {
            let color = theme.colors.foreground_muted;
            let spinner = spinner_of(names::REMOVING_SPINNER, px(8.), color);
            let place = div()
                .named(names::REMOVING)
                .size(sizes.icon())
                .flex_none()
                .flex()
                .items_center()
                .justify_center();
            Some(place.child(spinner).into_any_element())
        }
        GroupKey::Project(key) => {
            let mark = mark::project((key, title), group.state, backdrop, sizes, theme);
            // It is lighter in the text around it.
            let mark = mark.font_weight(FontWeight::NORMAL);
            Some(
                mark.named(names::project_state(group.state))
                    .into_any_element(),
            )
        }
        GroupKey::State(state) => Some(slot(mark::state(*state, sizes, theme))),
        GroupKey::All => None,
    }
}

const fn fold_icon(is_open: bool) -> Icon {
    if is_open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    }
}

fn inline_chevron(key: &GroupKey, is_open: bool, sizes: Sizes, theme: &Theme) -> impl IntoElement {
    let name = match key {
        GroupKey::Project(project) => names::project_chevron(project),
        _ => names::GROUP_CHEVRON,
    };
    div().named(name).flex_none().relative().top(px(1.)).child(
        fold_icon(is_open)
            .draw(sizes.tiny_icon(), sizes.sizing)
            .text_color(theme.colors.foreground_extra_muted),
    )
}

fn chevron(is_open: bool, sizes: Sizes, theme: &Theme) -> impl IntoElement {
    let size = sizes.small_icon();
    div()
        .named(names::GROUP_CHEVRON)
        .flex_none()
        // The middles of all icons at the end are on one line.
        .mr(px(2.) - size / 2.)
        .child(
            fold_icon(is_open)
                .draw(size, sizes.sizing)
                .text_color(theme.colors.foreground_muted),
        )
}

/// A mouse finds it while it is over the header.
fn add_button(
    key: &GroupKey,
    title: &str,
    add: Press,
    backdrop: &Backdrop,
    sizes: Sizes,
    theme: &Theme,
) -> Control {
    let name = names::group_add(key);
    let label = match key {
        GroupKey::Project(_) => format!("Create a new workspace for {title}"),
        _ => "Create a new workspace with no project".into(),
    };
    let (size, visible_size, beyond) = match sizes.is_touch() {
        true => (px(44.), px(28.), px(-20.)),
        false => (px(24.), px(24.), px(0.)),
    };
    let own = SharedString::from(name.as_str().to_owned());
    let (hovered, foreground) = (theme.colors.surface_sidebar_hover, theme.colors.foreground);
    let visible = div()
        .size(visible_size)
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .group_hover(own.clone(), move |place| place.bg(hovered))
        .child(
            Icon::Plus
                .draw(px(15.), sizes.sizing)
                .text_color(theme.colors.foreground_muted)
                .group_hover(own.clone(), move |icon| icon.text_color(foreground)),
        );
    let button = div()
        .group(own)
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .size(size)
        .mr(beyond)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        // The header behind it would close the group.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            add(event, window, cx);
        })
        .when(!sizes.shows_all(), |button| {
            button
                .opacity(0.)
                .group_hover(backdrop.item.clone(), |button| button.opacity(1.))
        })
        .child(visible);
    let tooltip = Tooltip::new("New workspace", Side::Bottom).at_once();
    Control::new(name, button, Ring::Around(radius::MD)).tooltip(tooltip)
}

/// A small line that ends a group, such as "Show 3 more".
pub(crate) fn link(
    name: Name,
    text: String,
    drawing: Option<Icon>,
    label: Option<String>,
    press: Press,
    sizes: Sizes,
    cx: &App,
) -> Control {
    let theme = cx.theme();
    let group = SharedString::from(name.as_str().to_owned());
    let (foreground, muted) = (theme.colors.foreground, theme.colors.foreground_muted);
    let (hovered, pressed) = (
        theme.colors.surface_sidebar_hover,
        theme.colors.surface_sidebar_selected,
    );
    let drawing = drawing.map(|drawing| {
        drawing
            .draw(sizes.tiny_icon(), sizes.sizing)
            .text_color(muted)
            .group_hover(group.clone(), move |icon| icon.text_color(foreground))
    });
    let element: gpui::Stateful<Div> = div()
        .group(group)
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label.unwrap_or_else(|| text.clone()))
        .flex_none()
        .h(sizes.height(Item::Link))
        .mb(sizes.gap())
        .pl(PADDING)
        .pr(END)
        .flex()
        .items_center()
        .gap_1()
        .rounded(radius::LG)
        .text_size(theme.font_sizes.sm)
        .line_height(sizes.line())
        .text_color(muted)
        .hover(move |link| link.bg(hovered).text_color(foreground))
        .active(move |link| link.bg(pressed).text_color(foreground))
        .on_click(press)
        .children(drawing)
        .child(div().min_w_0().truncate().child(text));
    Control::new(name, element, Ring::Around(radius::LG))
}
