//! The small marks that lead the items: how a workspace is, and which project it belongs to.

use std::f32::consts::TAU;

use gpui::prelude::*;
use gpui::{
    AnyElement, Div, FontWeight, Pixels, SharedString, Stateful, StyleRefinement, Svg, div, px, svg,
};
use paseo_ui::color::Color;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::RunningRing;
use paseo_ui::names::Named;
use paseo_ui::project_tile::{ProjectTile, initial_of_last, project_tile};
use paseo_ui::theme::{Theme, icon, radius};
use paseo_workspaces::{Dock, Kind, ProjectKey, State, Workspace, WorkspaceKey};

use crate::names;
use crate::sizes::{Sizes, TITLE_LINE};

const DOT: Pixels = px(6.);
const ALERT: Pixels = px(12.);
/// The place of a mark that something goes round in.
const RING_FRAME: Pixels = px(14.);
/// On the picture of a project, over its corner.
const BADGE: Pixels = px(12.);
const BADGE_BEYOND: Pixels = px(4.);

/// What the item paints behind a mark, which cuts itself out of the picture below with it.
#[derive(Debug, Clone)]
pub(crate) struct Backdrop {
    /// The item, by the name of its group.
    pub(crate) item: SharedString,
    pub(crate) is_selected: bool,
    of: Painter,
    /// Whether it looks as if the mouse were on it.
    is_lit: bool,
}

/// Each has colors of its own for an item under a mouse.
#[derive(Debug, Clone, Copy)]
enum Painter {
    Sidebar,
    Tabs,
    /// The tabs of the explorer.
    Explorer,
    Switcher,
    /// A list that opens over the chat.
    Panel,
}

impl Backdrop {
    pub(crate) fn of_item(item: SharedString, is_selected: bool) -> Self {
        Self {
            item,
            is_selected,
            of: Painter::Sidebar,
            is_lit: false,
        }
    }

    pub(crate) fn of_tab(item: SharedString, dock: Dock, is_selected: bool, is_lit: bool) -> Self {
        Self {
            item,
            is_selected,
            of: match dock {
                Dock::Main => Painter::Tabs,
                Dock::Explorer => Painter::Explorer,
            },
            is_lit,
        }
    }

    /// In a list that opens over the chat.
    pub(crate) fn of_panel(item: SharedString) -> Self {
        Self {
            item,
            is_selected: false,
            of: Painter::Panel,
            is_lit: false,
        }
    }

    pub(crate) fn of_choice(item: SharedString, is_active: bool) -> Self {
        Self {
            item,
            is_selected: is_active,
            of: Painter::Switcher,
            is_lit: false,
        }
    }

    /// As it is, under a mouse, and pressed or selected. A press does not change a tab.
    fn colors(&self, theme: &Theme) -> [Color; 3] {
        let colors = &theme.colors;
        let [plain, hovered, pressed, selected] = match self.of {
            Painter::Sidebar => [
                colors.surface_sidebar,
                colors.surface_sidebar_hover,
                colors.surface_sidebar_selected,
                colors.surface_sidebar_selected,
            ],
            Painter::Tabs => [
                colors.surface0,
                colors.surface_hover,
                colors.surface_hover,
                colors.surface_selected,
            ],
            Painter::Explorer => [
                colors.surface_sidebar,
                colors.surface_sidebar_hover,
                colors.surface_sidebar_hover,
                colors.surface_sidebar_selected,
            ],
            Painter::Panel => [
                colors.surface1,
                colors.surface2,
                colors.surface2,
                colors.surface2,
            ],
            Painter::Switcher => [
                colors.surface0,
                colors.surface_selected,
                colors.surface_selected,
                colors.surface_selected,
            ],
        };
        match self.is_selected {
            true => [selected; 3],
            false if self.is_lit => [hovered, hovered, pressed],
            false => [plain, hovered, pressed],
        }
    }

    /// `paint` gives the mark a color.
    fn behind(
        &self,
        mark: Stateful<Div>,
        paint: impl Fn(StyleRefinement, Color) -> StyleRefinement + Copy + 'static,
        theme: &Theme,
    ) -> Stateful<Div> {
        let [plain, hovered, pressed] = self.colors(theme);
        let mut mark = mark;
        *mark.style() = paint(mark.style().clone(), plain);
        mark.group_hover(self.item.clone(), move |mark| paint(mark, hovered))
            .group_active(self.item.clone(), move |mark| paint(mark, pressed))
    }
}

/// `None` where there is nothing to tell.
fn color(state: State, theme: &Theme) -> Option<Color> {
    let colors = &theme.colors;
    match state {
        State::NeedsInput => Some(colors.signals.status_dot_warning),
        State::Failed => Some(colors.signals.status_dot_danger),
        State::Attention => Some(colors.signals.status_dot_success),
        State::Running | State::Waiting => Some(colors.signals.status_dot_running),
        State::Done => None,
    }
}

fn dot(size: Pixels, color: Color) -> Div {
    div().size(size).flex_none().rounded_full().bg(color)
}

/// In the middle of a place as high as the title beside it.
fn slot(sizes: Sizes) -> Div {
    div()
        .relative()
        .w(sizes.icon())
        .h(TITLE_LINE)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
}

fn drawing(inner: &str, box_size: f32, size: Pixels) -> Svg {
    let file = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {box_size} {box_size}" fill="none" stroke-linecap="round" stroke-linejoin="round">{inner}</svg>"#
    );
    svg().data(file.as_bytes()).size(size).flex_none()
}

/// Eight short arcs. Their stroke is as thick at every size.
fn dashes(size: Pixels, radius: Pixels) -> Svg {
    let (size, radius) = (f32::from(size), f32::from(radius));
    let dash = TAU * radius / 16.;
    let middle = size / 2.;
    let ring = format!(
        r##"<circle cx="{middle}" cy="{middle}" r="{radius}" stroke="#000" stroke-width="1.5" stroke-linecap="butt" stroke-dasharray="{dash} {dash}" transform="rotate(-101.25 {middle} {middle})"/>"##
    );
    drawing(&ring, size, px(size))
}

/// As large as an icon of this size, for beside them.
pub(crate) fn waiting_icon(size: Pixels) -> Svg {
    dashes(size, size * 10. / 24.)
}

/// For something that waits until somebody starts it.
pub(crate) fn gear(size: Pixels) -> Svg {
    const GEAR: &str = concat!(
        "M10.5 7.63V6.37l-.787-.13c-.044-.175-.132-.349-.263-.61l.481-.652-.918-.913-.657",
        ".478a2.346 2.346 0 0 0-.612-.26L7.656 3.5H6.388l-.132.783c-.219.043-.394.13-.612",
        ".26l-.657-.478-.918.913.437.652c-.131.218-.175.392-.262.61l-.744.086v1.261l.787.",
        "13c.044.218.132.392.263.61l-.438.651.92.913.655-.434c.175.086.394.173.613.26l.13",
        "1.783h1.313l.131-.783c.219-.043.394-.13.613-.26l.656.478.918-.913-.48-.652c.13-.",
        "218.218-.435.262-.61l.656-.13zM7 8.283a1.285 1.285 0 0 1-1.313-1.305c0-.739.57-1",
        ".304 1.313-1.304.744 0 1.313.565 1.313 1.304 0 .74-.57 1.305-1.313 1.305z",
    );
    let file = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-0.5 -0.5 15 15"><circle cx="7" cy="7" r="6.25" fill="none" stroke="#000" stroke-width="1.25"/><path d="{GEAR}" fill="#000"/></svg>"##
    );
    svg().data(file.as_bytes()).size(size).flex_none()
}

fn waiting_ring() -> Svg {
    dashes(px(10.), px(4.25))
}

const fn stroke(sizing: Sizing) -> f32 {
    match sizing {
        Sizing::Pointer => 1.5,
        Sizing::Touch => 1.75,
    }
}

/// A circle like those of the icons, with something in it.
fn circle(inner: &str, size: Pixels, sizing: Sizing) -> Svg {
    let stroke = stroke(sizing);
    let radius = (24. - stroke) / 2.;
    let ring = format!(
        r##"<g stroke="#000" stroke-width="{stroke}"><circle cx="12" cy="12" r="{radius}"/>{inner}</g>"##
    );
    drawing(&ring, 24., size)
}

pub(crate) fn passed(size: Pixels, sizing: Sizing) -> Svg {
    circle(r#"<path d="M8 12.5L11 15.5L16.5 9"/>"#, size, sizing)
}

pub(crate) fn failed(size: Pixels, sizing: Sizing) -> Svg {
    let cross = r#"<path d="M8.5 8.5L15.5 15.5M15.5 8.5L8.5 15.5"/>"#;
    circle(cross, size, sizing)
}

/// A pie of which so many quarters are there.
pub(crate) fn pie(quarters: usize, size: Pixels, sizing: Sizing) -> Svg {
    let end = match quarters {
        0 => return circle("", size, sizing),
        1 => "0 0 1 19 12",
        2 => "0 0 1 12 19",
        3 => "0 1 1 5 12",
        _ => "0 1 1 12 19A7 7 0 0 1 12 5",
    };
    let pie = format!(r##"<path d="M12 12L12 5A7 7 {end}Z" fill="#000" stroke="none"/>"##);
    circle(&pie, size, sizing)
}

fn alert(sizing: Sizing, theme: &Theme) -> Div {
    let circle = drawing(
        r##"<circle cx="12" cy="12" r="10" fill="#000"/>"##,
        24.,
        ALERT,
    );
    let place = |drawing: Svg| drawing.absolute().inset_0();
    div()
        .relative()
        .size(ALERT)
        .flex_none()
        .child(place(circle).text_color(theme.colors.signals.status_dot_warning))
        .child(place(Icon::CircleAlert.draw(ALERT, sizing)).text_color(theme.colors.surface0))
}

fn ring_frame() -> Div {
    div()
        .size(RING_FRAME)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
}

/// How a workspace is, before its title.
pub(crate) fn status(own: &Workspace, sizes: Sizes, theme: &Theme) -> Stateful<Div> {
    let running = theme.colors.signals.status_dot_running;
    let mark = match own.state {
        State::Running => ring_frame().child(RunningRing::new(running)),
        State::Waiting => ring_frame().child(
            div()
                .named(names::WAITING_RING)
                .child(waiting_ring().text_color(running)),
        ),
        State::NeedsInput => alert(sizes.sizing, theme),
        State::Attention => dot(DOT, theme.colors.signals.status_dot_success),
        // Without it, the row would look like the header of a project.
        State::Done => dot(DOT, theme.colors.foreground_extra_muted).opacity(0.3),
        State::Failed => div().child(
            kind(own.kind)
                .draw(sizes.small_icon(), sizes.sizing)
                .text_color(theme.colors.foreground_muted),
        ),
    };
    let badge = (own.state == State::Failed).then(|| {
        dot(DOT + px(2.), theme.colors.signals.status_dot_danger)
            .absolute()
            .right_0()
            .bottom_0()
            .border_1()
            .border_color(theme.colors.surface0)
    });
    slot(sizes)
        .child(mark)
        .children(badge)
        .named(names::status(own.state))
}

const fn kind(kind: Kind) -> Icon {
    match kind {
        Kind::Folder => Icon::Folder,
        Kind::LocalCheckout => Icon::Monitor,
        Kind::Worktree => Icon::FolderGit2,
    }
}

/// The picture of a project in a list or a field.
pub(crate) fn picture(key: &ProjectKey, name: &str) -> ProjectTile {
    let letter = initial_of_last(name).unwrap_or_else(|| "?".into());
    project_tile(&key.0, Some(letter), icon::MD)
        .text_size(px(10.))
        .line_height(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
}

/// Whether the user has picked the workspace, while they pick out several.
pub(crate) fn checkbox(
    key: &WorkspaceKey,
    is_picked: bool,
    sizes: Sizes,
    theme: &Theme,
) -> Stateful<Div> {
    let size = match sizes.sizing {
        Sizing::Pointer => px(15.),
        Sizing::Touch => px(18.),
    };
    let check = r##"<path d="M20 6 9 17l-5-5" stroke="#000" stroke-width="2.5"/>"##;
    let accent = theme.colors.accent;
    let square = div()
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::SM)
        .border(px(1.5))
        .border_color(theme.colors.border_accent)
        .when(is_picked, |square| {
            let check = drawing(check, 24., px(11.));
            square
                .border_color(accent)
                .bg(accent)
                .child(check.text_color(theme.colors.accent_foreground))
        });
    slot(sizes).child(square).named(names::checkbox(key))
}

/// The picture of a project, with how it is in the corner.
pub(crate) fn project(
    (key, name): (&ProjectKey, &str),
    state: Option<State>,
    backdrop: &Backdrop,
    sizes: Sizes,
    theme: &Theme,
) -> Div {
    let tile = tile(key, name, sizes.icon())
        .text_size(px(9.))
        .line_height(px(11.));
    let badge = state.and_then(|state| badge(state, backdrop, sizes.sizing, theme));
    let tile = div().relative().flex_none().child(tile);
    slot(sizes).child(tile.children(badge))
}

/// The icon of a project, or its first letter on its color.
pub(crate) fn tile(key: &ProjectKey, name: &str, size: Pixels) -> ProjectTile {
    project_tile(&key.0, initial_of_last(name), size)
}

fn badge(state: State, backdrop: &Backdrop, sizing: Sizing, theme: &Theme) -> Option<AnyElement> {
    let color = color(state, theme)?;
    let (frame, mark) = match state {
        State::Running => (ring_frame(), RunningRing::new(color).into_any_element()),
        State::Waiting => (
            ring_frame(),
            waiting_ring().text_color(color).into_any_element(),
        ),
        State::NeedsInput => (div(), alert(sizing, theme).into_any_element()),
        _ => (div(), dot(DOT, color).into_any_element()),
    };
    let is_ring = matches!(state, State::Running | State::Waiting);
    // Around the same middle.
    let (size, beyond) = if is_ring {
        (RING_FRAME, BADGE_BEYOND + (RING_FRAME - BADGE) / 2.)
    } else {
        (BADGE, BADGE_BEYOND)
    };
    let badge = frame
        .absolute()
        .right(-beyond)
        .bottom(-beyond)
        .size(size)
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .child(mark)
        .named(names::PROJECT_BADGE)
        .role(gpui::Role::Status)
        .aria_label(state.label());
    Some(
        backdrop
            .behind(badge, |mark, color| mark.bg(color), theme)
            .into_any_element(),
    )
}

/// Beside a text, with no space around what there is to see.
pub(crate) fn plain(state: State, theme: &Theme) -> Div {
    let color = color(state, theme).unwrap_or(theme.colors.border);
    let ring = |drawing: AnyElement| ring_frame().m(px(-1.)).child(drawing);
    match state {
        State::Running => ring(RunningRing::new(color).into_any_element()),
        State::Waiting => ring(waiting_ring().text_color(color).into_any_element()),
        _ => dot(DOT, color),
    }
}

/// The icon of a tab, with how its agent or terminal is in the corner. The original calls both an
/// agent.
pub(crate) fn tab(
    (picture, size): (AnyElement, Pixels),
    state: Option<State>,
    backdrop: &Backdrop,
    theme: &Theme,
) -> Div {
    let badge = state.and_then(|state| small_badge(state, backdrop, theme));
    let place = div().relative().size(size).flex_none();
    place.child(picture).children(badge)
}

/// An icon that stands for a tab.
pub(crate) fn tab_icon(
    (icon, size): (Icon, Pixels),
    color: Color,
    backdrop: &Backdrop,
    theme: &Theme,
) -> (AnyElement, Pixels) {
    let hovered = theme.colors.foreground;
    let icon = icon.draw(size, Sizing::Pointer).text_color(color);
    let icon = match backdrop.of {
        Painter::Tabs | Painter::Explorer => {
            icon.group_hover(backdrop.item.clone(), move |icon| icon.text_color(hovered))
        }
        Painter::Sidebar | Painter::Switcher | Painter::Panel => icon,
    };
    (icon.into_any_element(), size)
}

/// How something is, in the corner of its picture. It cuts less out of it than the one of a project
/// in the list.
pub(crate) fn small_badge(
    state: State,
    backdrop: &Backdrop,
    theme: &Theme,
) -> Option<Stateful<Div>> {
    let color = color(state, theme)?;
    let corner = |beyond: Pixels| div().absolute().right(-beyond).bottom(-beyond);
    let ring = |drawing: AnyElement, label: &'static str| {
        let ring = corner(px(5.))
            .rounded_full()
            .child(ring_frame().child(drawing));
        let ring = ring.named(names::TAB_BADGE).role(gpui::Role::Status);
        backdrop.behind(ring.aria_label(label), |mark, color| mark.bg(color), theme)
    };
    let dot = |color: Color| {
        let dot = div().size(DOT).rounded_full().bg(color);
        // The color would show around a border.
        let ring = corner(px(2.)).p_px().rounded_full().child(dot);
        let ring = ring.named(names::TAB_BADGE);
        backdrop.behind(ring, |mark, color| mark.bg(color), theme)
    };
    Some(match state {
        State::Running => ring(RunningRing::new(color).into_any_element(), "Agent running"),
        State::Waiting => ring(
            waiting_ring().text_color(color).into_any_element(),
            "Agent waiting",
        ),
        State::NeedsInput => corner(px(3.))
            .child(alert(Sizing::Pointer, theme))
            .named(names::TAB_BADGE),
        State::Failed | State::Attention | State::Done => dot(color),
    })
}

/// What stands before the name of a state.
pub(crate) fn state(state: State, sizes: Sizes, theme: &Theme) -> Svg {
    let (size, sizing) = (sizes.small_icon(), sizes.sizing);
    let drawing = match state {
        State::NeedsInput => Icon::CircleAlert.draw(size, sizing),
        State::Failed => Icon::CircleX.draw(size, sizing),
        State::Attention | State::Done => Icon::CircleCheck.draw(size, sizing),
        State::Running => pie(2, size, sizing),
        State::Waiting => waiting_icon(size),
    };
    drawing.text_color(color(state, theme).unwrap_or(theme.colors.foreground_muted))
}
