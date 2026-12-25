//! What a page of settings is made of: titles, cards and the rows in them.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Pixels, Role, SharedString, Toggled, Window, div, px, relative};

use crate::control::{Control, Press, Ring, Tooltip};
use crate::floating::Side;
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::switch::switch;
use crate::theme::{ActiveTheme, Theme, icon, radius};

/// What the rows that open something share, for the arrow at their end.
const OPENING: &str = "opening-row";

/// The text of something. Not in Paseo.
pub fn text_name(what: &str) -> Name {
    Name::of("settings-text", what)
}

/// The height of a line that asks for none, measured in a browser on a Mac.
pub fn line(size: Pixels, window: &Window) -> Pixels {
    let measured = [(12., 15.), (14., 17.), (16., 18.), (26., 30.)];
    let known = measured.iter().find(|(known, _)| px(*known) == size);
    known.map_or_else(|| line_height(size, window), |(_, line)| px(*line))
}

/// Some choices that belong together, under a title.
pub fn section(
    title: impl Into<SharedString>,
    content: impl IntoElement,
    theme: &Theme,
    window: &Window,
) -> Div {
    section_with(title, Beside::default(), content, theme, window)
}

/// What stands beside the title of a section.
#[derive(Default)]
pub struct Beside {
    /// Before the title.
    pub icon: Option<AnyElement>,
    /// Tells more about the section.
    pub info: Option<(Name, &'static str)>,
    pub end: Option<AnyElement>,
}

pub fn section_with(
    title: impl Into<SharedString>,
    beside: Beside,
    content: impl IntoElement,
    theme: &Theme,
    window: &Window,
) -> Div {
    let title = title.into();
    let info = beside.info.map(|(name, text)| {
        let button = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(format!("About {title}"))
            .p_1()
            .ml(px(-4.))
            .child(
                Icon::Info
                    .draw(icon::SM, Sizing::Pointer)
                    .text_color(theme.colors.foreground_muted),
            );
        let mut tip = Tooltip::new(text, Side::Top);
        tip.delay = Duration::ZERO;
        Control::new(name, button, Ring::Around(radius::MD)).tooltip(tip)
    });
    // A button there makes the line no higher.
    let end = beside
        .end
        .map(|end| div().h_0().flex().items_center().child(end));
    let size = theme.font_sizes.sm;
    div()
        .mb_6()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .mb_3()
                .ml_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .children(beside.icon)
                        .child(
                            div()
                                .named(text_name(&title))
                                .text_size(size)
                                .line_height(line(size, window))
                                .text_color(theme.colors.foreground_muted)
                                .child(title),
                        )
                        .children(info),
                )
                .children(end),
        )
        .child(content)
}

pub fn card(theme: &Theme) -> Div {
    div()
        .bg(theme.colors.surface1)
        .rounded(radius::LG)
        .border_1()
        .border_color(theme.colors.border)
}

/// Rows with lines between them.
pub fn rows(rows: impl IntoIterator<Item = impl IntoElement>, theme: &Theme) -> Div {
    let line = theme.colors.border;
    let rows = rows.into_iter().enumerate().map(|(at, row)| {
        let row = div().child(row);
        if at == 0 {
            row
        } else {
            row.border_t_1().border_color(line)
        }
    });
    card(theme).children(rows)
}

/// Rounds what can be pressed like the card that it fills from side to side. GPUI does not cut it
/// off at the corners of the card.
pub fn round<R: Styled + FluentBuilder>(row: R, (is_first, is_last): (bool, bool)) -> R {
    let inside = radius::LG - px(1.);
    row.when(is_first, |row| row.rounded_t(inside))
        .when(is_last, |row| row.rounded_b(inside))
}

/// `rows` of which each can be pressed.
pub fn buttons(rows_of: Vec<Control>, theme: &Theme) -> Div {
    let count = rows_of.len();
    let round = |(at, row)| round(row, (at == 0, at + 1 == count));
    rows(rows_of.into_iter().enumerate().map(round), theme)
}

/// How much room the control of a row takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    /// What it needs.
    Own,
    /// A fixed width beside the text, and all there is below it.
    Fill,
}

/// Something that can be chosen. Its control goes below the text if there is no room beside it.
pub fn row(
    texts: (SharedString, Option<SharedString>),
    control: (AnyElement, Room),
    sizing: Sizing,
    theme: &Theme,
    window: &Window,
) -> Div {
    row_with(None, texts, control, sizing, theme, window)
}

/// A row with an icon before the text.
pub fn row_with(
    icon: Option<AnyElement>,
    (title, hint): (SharedString, Option<SharedString>),
    (control, room): (AnyElement, Room),
    sizing: Sizing,
    theme: &Theme,
    window: &Window,
) -> Div {
    let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
    let title = div()
        .named(text_name(&title))
        .text_size(base)
        .line_height(line(base, window))
        .text_color(theme.colors.foreground)
        .child(title);
    let least = if hint.is_some() { 120. } else { 100. };
    let hint = hint.map(|hint| {
        div()
            .named(text_name(&hint))
            .mt_1()
            .text_size(small)
            .line_height(line(small, window))
            .text_color(theme.colors.foreground_muted)
            .child(hint)
    });
    let mut text = div()
        .flex()
        .items_center()
        .gap_3()
        .flex_shrink(1.)
        .flex_basis(px(least))
        .min_w_0()
        .children(icon.map(|icon| div().flex_none().child(icon)))
        .child(div().flex_1().min_w_0().child(title).children(hint));
    text.style().flex_grow = Some(999.);
    let control = div()
        .flex_shrink(1.)
        .min_w_0()
        .max_w(relative(1.))
        .map(|around| match room {
            Room::Own => around.flex_grow(0.),
            Room::Fill => around.flex_grow(1.).flex_basis(px(240.)),
        })
        .child(control);
    // As tall as one with a switch.
    let switch = match sizing {
        Sizing::Pointer => px(20.),
        Sizing::Touch => px(26.),
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        // What is lower than a switch stays at the top.
        .content_start()
        .justify_between()
        .gap_3()
        .p_4()
        .min_h(switch + px(32.))
        .child(text)
        .child(control)
}

/// How tall the rows are and how much room is around what they hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Density {
    /// On a page of settings.
    Page(Sizing),
    /// In a sheet, where all rows are as tall as a finger needs.
    Sheet,
}

impl Density {
    fn around(self, row: Div) -> Div {
        match self {
            Self::Page(Sizing::Pointer) => row.p_4().min_h(px(52.)),
            Self::Page(Sizing::Touch) => row.p_4().min_h(px(58.)),
            Self::Sheet => row.px_4().py_2().min_h(px(44.)),
        }
    }
}

/// The frame of a row that opens something. Whoever calls it adds what stands after the icon.
/// Without `open` it stays as it is.
pub fn opening_row(
    name: Name,
    spoken: SharedString,
    icon: Option<AnyElement>,
    open: Option<Press>,
    density: Density,
    theme: &Theme,
) -> impl FnOnce(Vec<AnyElement>) -> Control + use<> {
    let (hovered, pressed) = (theme.colors.surface2, theme.colors.surface3);
    let row = density
        .around(div())
        .named(name.clone())
        .group(OPENING)
        .role(Role::Button)
        .aria_label(spoken)
        .w_full()
        .flex()
        .items_center()
        .when(open.is_some(), |row| {
            row.hover(move |row| row.bg(hovered))
                .active(move |row| row.bg(pressed))
        })
        .children(icon.map(|icon| div().flex_none().mr_3().child(icon)));
    move |rest| {
        let row = Control::new(name, row.children(rest), Ring::Inside(px(0.)));
        match open {
            Some(open) => row.on_click(open),
            None => row.inert(true),
        }
    }
}

/// What a row says about what it opens.
#[derive(Default)]
pub struct Detail {
    pub label: SharedString,
    pub hint: Option<SharedString>,
    pub icon: Option<AnyElement>,
    /// What is chosen there.
    pub summary: Option<SharedString>,
    pub summary_icon: Option<AnyElement>,
    /// What a screen reader says, if that is not the label with the summary.
    pub spoken: Option<SharedString>,
}

/// A row that opens a detail. Without `open` it has no arrow.
pub fn detail_row(
    name: Name,
    detail: Detail,
    open: Option<Press>,
    density: Density,
    theme: &Theme,
    window: &Window,
) -> Control {
    let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
    let (foreground, muted) = (theme.colors.foreground, theme.colors.foreground_muted);
    let Detail {
        label,
        hint,
        icon,
        summary,
        summary_icon,
        spoken,
    } = detail;
    let spoken = spoken.unwrap_or_else(|| match &summary {
        Some(summary) => format!("{label}, {summary}").into(),
        None => label.clone(),
    });
    let has_hint = hint.is_some();
    let label = div()
        .text_size(base)
        .line_height(line(base, window))
        .text_color(foreground)
        .child(label);
    let hint = hint.map(|hint| {
        div()
            .mt_1()
            .text_size(small)
            .line_height(line(small, window))
            .text_color(muted)
            .child(hint)
    });
    let text = if has_hint {
        div().flex_1().min_w_0().mr_3()
    } else {
        // What is chosen gets shorter before the label does.
        div().flex_none().max_w(relative(0.75)).pr_3().mr_auto()
    };
    let text = text.child(label).children(hint);
    let summary = summary.map(|summary| {
        div()
            .mr_2()
            .min_w_0()
            .truncate()
            .text_size(base)
            .line_height(line(base, window))
            .text_color(muted)
            .child(summary)
    });
    let arrow = open.is_some().then(|| {
        div().flex_none().mr(px(-4.)).child(
            Icon::ChevronRight
                .draw(icon::SM, Sizing::Pointer)
                .text_color(muted)
                .group_hover(OPENING, move |icon| icon.text_color(foreground)),
        )
    });
    let end = div()
        .flex()
        .items_center()
        .flex_shrink(1.)
        .min_w_0()
        .when(has_hint, |end| end.max_w(relative(0.5)))
        .children(summary_icon.map(|icon| div().flex_none().mr(px(6.)).child(icon)))
        .children(summary)
        .children(arrow);
    let row = opening_row(name, spoken, icon, open, density, theme);
    row(vec![text.into_any_element(), end.into_any_element()])
}

/// The row of a sheet for something that is on or off. Without `turn` it can't be changed now.
pub fn switch_row(
    name: Name,
    label: SharedString,
    icon: AnyElement,
    (is_on, turn): (bool, Option<Press>),
    sizing: Sizing,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let control = switch(name, label.clone(), is_on, turn, sizing, window, cx);
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    let label = div()
        .text_size(size)
        .line_height(line(size, window))
        .text_color(theme.colors.foreground)
        .child(label);
    Density::Sheet
        .around(div())
        .flex()
        .items_center()
        // As in the original, the row of a small switch leaves all room that is left below it.
        .flex_wrap()
        .content_start()
        .child(div().flex_none().mr_3().child(icon))
        .child(div().flex_1().min_w_0().mr_3().child(label))
        .child(div().flex_none().child(control))
}

/// One of several choices, of which a card shows all.
#[derive(Default)]
pub struct Choice {
    pub label: SharedString,
    pub hint: Option<SharedString>,
    pub icon: Option<AnyElement>,
    pub is_chosen: bool,
    /// Whoever takes it should think twice.
    pub is_risky: bool,
}

/// The row of a choice. Without `choose` it is pale.
pub fn choice_row(
    name: Name,
    choice: Choice,
    choose: Option<Press>,
    theme: &Theme,
    window: &Window,
) -> Control {
    let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
    let colors = &theme.colors;
    let hovered = colors.surface2;
    let color = if choice.is_risky {
        colors.signals.status_warning
    } else {
        colors.foreground
    };
    let hint = choice.hint.map(|hint| {
        div()
            .mt_1()
            .text_size(small)
            .line_height(line(small, window))
            .text_color(colors.foreground_muted)
            .line_clamp(2)
            .child(hint)
    });
    let label = div()
        .truncate()
        .text_size(base)
        .line_height(line(base, window))
        .text_color(color)
        .child(choice.label.clone());
    let check = choice.is_chosen.then(|| {
        Icon::Check
            .draw(icon::SM, Sizing::Pointer)
            .text_color(colors.foreground)
    });
    let row = Density::Sheet
        .around(div())
        .named(name.clone())
        .role(Role::RadioButton)
        .aria_label(choice.label)
        .aria_toggled(Toggled::from(choice.is_chosen))
        .w_full()
        .flex()
        .items_center()
        .when(choose.is_some(), |row| {
            row.hover(move |row| row.bg(hovered))
                .active(move |row| row.bg(hovered))
        })
        .children(choice.icon.map(|icon| div().flex_none().mr_3().child(icon)))
        .child(div().flex_1().min_w_0().child(label).children(hint))
        .child(
            div()
                .flex_none()
                .w(icon::SM)
                .ml_3()
                .flex()
                .justify_center()
                .children(check),
        );
    let row = Control::new(name, row, Ring::Inside(px(0.)));
    match choose {
        Some(choose) => row.on_click(choose),
        None => row.disabled(true),
    }
}
