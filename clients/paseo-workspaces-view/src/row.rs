//! The row of a workspace.

use gpui::prelude::*;
use gpui::{
    App, Div, Entity, FontWeight, MouseButton, MouseDownEvent, Role, SharedString, Toggled, Window,
    div, px,
};
use paseo_content::diff::compact;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_workspaces::{Row, RowItem, State, Trailing, Workspace};

use crate::ago::ago;
use crate::lifted;
use crate::mark::{self, Backdrop};
use crate::menu::{self, Kebab, TIME_BEYOND};
use crate::meta::{self, service_label, shown_service};
use crate::names;
use crate::renaming::TitleField;
use crate::sizes::{END, Item, PADDING, Sizes};
use crate::view::Look;

pub(crate) type Heard<E> = Box<dyn Fn(&E, &mut Window, &mut App)>;

/// What pressing it does.
pub(crate) struct Presses {
    pub(crate) row: Press,
    /// The mouse went down on it.
    pub(crate) hold: Heard<MouseDownEvent>,
    /// The page of its pull request.
    pub(crate) open_change: Press,
    /// The mouse came to the row, or left it.
    pub(crate) hover: Heard<bool>,
    /// The keyboard did.
    pub(crate) focus: Heard<bool>,
    pub(crate) right: Heard<MouseDownEvent>,
}

/// What a row has only for a while.
#[derive(Default)]
pub(crate) struct Extras {
    pub(crate) kebab: Option<Kebab>,
    /// The mouse is over it, and its menu is not open there.
    pub(crate) is_hovered: bool,
    /// It looks as under the mouse then, though the menu covers it.
    pub(crate) has_open_menu: bool,
    /// While the user picks out several, whether this is one of them.
    pub(crate) is_picked: Option<bool>,
    /// The user moves it to another place.
    pub(crate) is_dragged: bool,
    /// In place of its title.
    pub(crate) field: Option<Entity<TitleField>>,
    /// Beside it, and those that just leave.
    pub(crate) cards: Vec<gpui::AnyElement>,
    /// While the key is held that goes to it.
    pub(crate) number: Option<usize>,
}

pub(crate) fn row(
    row: &Row,
    is_selected: bool,
    presses: Presses,
    extras: Extras,
    look: &Look,
    cx: &App,
) -> Control {
    let sizes = look.sizes;
    let theme = cx.theme();
    let own = &*row.workspace;
    let name = names::row(&own.key);
    // Only those that are picked stand out then, and not the open one.
    let is_selected = extras.is_picked.unwrap_or(is_selected);
    let is_dragged = extras.is_dragged;
    let is_bright = is_selected || is_dragged;
    let backdrop = Backdrop::of_item(name.as_str().to_owned().into(), is_bright);
    let (hovered, selected) = (
        theme.colors.surface_sidebar_hover,
        theme.colors.surface_sidebar_selected,
    );
    let dim = if own.is_archiving { 0.55 } else { 1. };
    let is_editing = extras.field.is_some();
    let is_picking = extras.is_picked.is_some();
    let title = match extras.field {
        Some(field) => div().flex_1().min_w_0().child(field).into_any_element(),
        None => {
            let is_bright = extras.has_open_menu || extras.is_picked == Some(true);
            title(own, (is_bright, is_dragged), look, &backdrop, theme).into_any_element()
        }
    };
    let number = extras.number;
    // Elsewhere the menu has its place, but nobody needs that now.
    let trail = if sizes.shows_all() && !is_picking {
        Trail::Absent
    } else if extras.number.is_some() || own.is_archiving {
        Trail::Hidden
    } else {
        Trail::Shown
    };
    let has_scrim = extras.is_hovered && !sizes.shows_all();
    let actions = extras.kebab.map(|mut kebab| {
        let archive = kebab.archive.take();
        let scrim = has_scrim.then(|| menu::scrim(&backdrop, archive.is_some(), sizes, theme));
        let archive = archive.map(|press| menu::archive_button(press, &own.key, sizes, theme));
        Actions {
            scrim: scrim.map(IntoElement::into_any_element),
            buttons: archive
                .into_iter()
                .chain([kebab.draw(&own.key, sizes, theme)])
                .collect(),
        }
    });
    let line = div()
        .flex()
        .items_start()
        .gap_2()
        .child(title)
        .child(at_end(own, &backdrop, actions, trail, look, theme));
    let details = meta::meta(row, look, presses.open_change, cx);
    let element = div()
        .group(backdrop.item.clone())
        .named(name.clone())
        .map(|row| match extras.is_picked {
            None => row.role(Role::Button).aria_selected(is_selected),
            Some(is_picked) => row
                .role(Role::CheckBox)
                .aria_toggled(Toggled::from(is_picked)),
        })
        .aria_label(label(row, look))
        .flex_none()
        .min_h(sizes.height(Item::Row))
        .mb(sizes.gap())
        .py(sizes.padding())
        .pl(PADDING)
        .pr(END)
        .flex()
        .items_center()
        .rounded(radius::LG)
        .relative()
        .when(is_dragged, |row| row.opacity(lifted::OPACITY))
        .children(extras.cards)
        .map(|row| match (is_selected, is_editing) {
            _ if is_dragged => row
                .border_1()
                .border_color(gpui::transparent_black())
                .child(lifted::behind(lifted::beyond(), theme)),
            (true, _) => row.bg(selected),
            (false, true) => row,
            (false, false) => row
                .when(extras.has_open_menu, |row| row.bg(hovered))
                .hover(move |row| row.bg(hovered))
                .active(move |row| row.bg(selected)),
        })
        .when(!sizes.shows_all(), |row| row.on_hover(presses.hover))
        .when(!is_editing, |row| {
            row.on_mouse_down(MouseButton::Left, presses.hold)
                .on_click(presses.row)
        })
        .when(!is_editing && !own.is_archiving && !is_picking, |row| {
            row.on_mouse_down(MouseButton::Right, presses.right)
        })
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .when(is_dragged, |content| content.mx(lifted::beyond()))
                .flex()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .opacity(dim)
                        .child(match extras.is_picked {
                            Some(is_picked) => {
                                mark::checkbox(&own.key, is_picked, sizes, theme).into_any_element()
                            }
                            None => leading(row, &backdrop, sizes, theme),
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(line)
                        .children(details.map(|line| line.opacity(dim))),
                )
                .children(
                    number
                        .filter(|_| !is_picking)
                        .map(|number| draw_number(number, own, theme)),
                ),
        );
    let focus = presses.focus;
    Control::new(name, element, Ring::Around(radius::LG))
        .on_keyboard(move |is_on, window, cx| focus(&is_on, window, cx))
}

/// Over the end of the title.
fn draw_number(number: usize, own: &Workspace, theme: &Theme) -> impl IntoElement {
    div()
        .named(names::number(&own.key))
        .absolute()
        .top(px(1.))
        .right_0()
        .min_w(px(18.))
        .h(px(18.))
        .px_1()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::SM)
        .border_1()
        .border_color(theme.colors.surface2)
        .bg(theme.colors.surface0)
        .text_size(theme.font_sizes.sm)
        .font_weight(FontWeight::MEDIUM)
        .line_height(px(14.))
        .text_color(theme.colors.foreground_muted)
        .child(number.to_string())
}

/// All that a screen reader says of it.
fn label(row: &Row, look: &Look) -> String {
    let own = &*row.workspace;
    let parts = [
        row.project.clone(),
        Some(look.shown.title(own).to_owned()),
        own.change.as_ref().map(|change| change.label()),
        shown_service(own, look.sizes).map(service_label),
        (own.state != State::Done).then(|| own.state.label().to_owned()),
    ];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    parts.join(", ")
}

fn leading(row: &Row, backdrop: &Backdrop, sizes: Sizes, theme: &Theme) -> gpui::AnyElement {
    let own = &*row.workspace;
    match (&own.project, &row.project) {
        (Some(key), Some(name)) => {
            mark::project((key, name), Some(own.state), backdrop, sizes, theme)
                .named(names::row_project(&own.key))
                .into_any_element()
        }
        _ => mark::status(own, sizes, theme).into_any_element(),
    }
}

fn title(
    own: &Workspace,
    // The mouse is always over a row that it drags, which should not tell anything then.
    (is_bright, is_dragged): (bool, bool),
    look: &Look,
    backdrop: &Backdrop,
    theme: &Theme,
) -> impl IntoElement {
    let sizes = look.sizes;
    let title = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(theme.font_sizes.base)
        .line_height(sizes.title_line())
        .text_color(theme.colors.foreground)
        .named(names::title(&own.key));
    let title = if own.is_archiving {
        title.opacity(0.45)
    } else {
        title
            .opacity(if is_bright { 1. } else { 0.76 })
            .when(!is_dragged, |title| {
                title.group_hover(backdrop.item.clone(), |title| title.opacity(1.))
            })
    };
    title.child(SharedString::from(look.shown.title(own).to_owned()))
}

/// The time or how much changed, at the end of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trail {
    Shown,
    /// Something else is there for a moment. It keeps its place, or the title would move.
    Hidden,
    Absent,
}

/// What the mouse finds at the end of a row.
struct Actions {
    scrim: Option<gpui::AnyElement>,
    buttons: Vec<Control>,
}

/// Beside the title: what it waits for, and since when it is how it is.
fn at_end(
    own: &Workspace,
    backdrop: &Backdrop,
    actions: Option<Actions>,
    trail: Trail,
    look: &Look,
    theme: &Theme,
) -> Div {
    let has = |item| look.shown.items.has(item);
    let sizes = look.sizes;
    let colors = &theme.colors;
    let waits = (own.waits_for > 0 && has(RowItem::Waiting)).then(|| {
        let drawing = mark::waiting_icon(icon::XS);
        meta::count(
            drawing,
            own.waits_for,
            colors.signals.status_dot_running,
            sizes,
            theme,
        )
        .named(names::waiting_count(&own.key))
    });
    let beats = (own.heartbeats > 0 && has(RowItem::Heartbeats)).then(|| {
        let drawing = Icon::HeartPulse.draw(icon::XS, look.sizes.sizing);
        let many = if own.heartbeats == 1 { "" } else { "s" };
        meta::count(
            drawing,
            own.heartbeats,
            colors.foreground_muted,
            sizes,
            theme,
        )
        .named(names::heartbeats(&own.key))
        .aria_label(format!("{} heartbeat{many}", own.heartbeats))
    });
    div()
        .flex_none()
        .flex()
        .items_start()
        .gap(px(6.))
        .children(waits)
        .children(beats)
        .child(
            slot(own, backdrop, trail, look, theme).when_some(actions, |slot, actions| {
                slot.children(actions.scrim).child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .h(sizes.title_line())
                        .flex()
                        .items_center()
                        .children(actions.buttons),
                )
            }),
        )
}

/// The time, or how much changed. Without a mouse to find it with, the menu of the row has its
/// place.
fn slot(own: &Workspace, backdrop: &Backdrop, trail: Trail, look: &Look, theme: &Theme) -> Div {
    let sizes = look.sizes;
    let colors = &theme.colors;
    let trailing = match look.shown.trailing {
        Trailing::Time => own
            .since
            .map(|since| time(ago(since, &look.now).0, backdrop, sizes, theme).into_any_element()),
        Trailing::Diff => own
            .diff
            .map(|own| diff(own, sizes, theme).into_any_element()),
        Trailing::None => None,
    };
    let trailing = trailing.filter(|_| trail != Trail::Absent).map(|own_text| {
        div()
            // It ends where the icons at the end of other items end.
            .mr(-TIME_BEYOND)
            .when(trail == Trail::Hidden, |text| text.opacity(0.))
            .child(own_text)
    });
    let is_wide = trailing.is_some() || trail == Trail::Absent;
    let spinner = own.is_archiving.then(|| {
        div()
            .named(names::ARCHIVING)
            .absolute()
            .top_0()
            .right_0()
            .w(px(18.))
            .h(sizes.title_line())
            .flex()
            .items_center()
            .justify_center()
            .child(spinner(
                names::ARCHIVING_SPINNER,
                SpinnerSize::Tiny,
                colors.foreground_muted,
            ))
    });
    // Without a time there is a title below the spinner.
    let covers_title = own.is_archiving && !is_wide;
    div()
        .relative()
        .min_h(sizes.title_line())
        .when(is_wide, |slot| slot.min_w(px(18.)))
        .flex()
        .flex_col()
        .items_end()
        .when(sizes.is_scaled(), |slot| slot.justify_center())
        .children(trailing)
        .children(covers_title.then(|| menu::scrim(backdrop, false, sizes, theme)))
        .children(spinner)
}

fn time(text: String, backdrop: &Backdrop, sizes: Sizes, theme: &Theme) -> impl IntoElement {
    let colors = &theme.colors;
    let color = match backdrop.is_selected {
        true => colors.foreground_sidebar_selected,
        false => colors.foreground_extra_muted,
    };
    let (hovered, pressed) = (
        colors.foreground_sidebar_hover,
        colors.foreground_sidebar_selected,
    );
    div()
        .named(names::TIMESTAMP)
        .whitespace_nowrap()
        .text_size(theme.font_sizes.sm)
        .line_height(sizes.title_line())
        .text_color(color)
        .when(!backdrop.is_selected, |time| {
            time.group_hover(backdrop.item.clone(), move |time| time.text_color(hovered))
                .group_active(backdrop.item.clone(), move |time| time.text_color(pressed))
        })
        .child(text)
}

/// How many lines are new and gone.
fn diff((new, gone): (u64, u64), sizes: Sizes, theme: &Theme) -> impl IntoElement {
    let signals = &theme.colors.signals;
    let count = |sign: char, count, color| {
        let text = format!("{sign}{}", compact(count));
        div().text_color(color).child(text)
    };
    div()
        .named(names::DIFF)
        .h(sizes.title_line())
        .flex()
        .items_center()
        .gap_1()
        .whitespace_nowrap()
        .text_size(theme.font_sizes.sm)
        .child(count('+', new, signals.status_success))
        .child(count('-', gone, signals.status_danger))
}
