//! What a page of settings is made of: titles, cards and the rows in them.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, MouseButton, Pixels, Role, SharedString, Stateful, Toggled, Window, div,
    px, relative,
};

use crate::color::Color;
use crate::control::{Control, Press, Ring};
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::loader::{pulsing, spinner_of};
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
    let info = beside.info.map(|info| info_tip(info, &title, theme));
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

/// What a [`row`] says.
#[derive(Default)]
pub struct Texts {
    pub title: Option<SharedString>,
    /// Tells more about it.
    pub info: Option<(Name, &'static str)>,
    pub hint: Option<SharedString>,
    /// What went wrong, below the hint.
    pub problem: Option<SharedString>,
    /// Anything else, below that.
    pub note: Option<AnyElement>,
}

impl Texts {
    pub fn new(title: impl Into<SharedString>, hint: impl Into<SharedString>) -> Self {
        (title.into(), Some(hint.into())).into()
    }

    /// Without a title.
    pub fn hint(hint: impl Into<SharedString>) -> Self {
        Self {
            hint: Some(hint.into()),
            ..Self::default()
        }
    }
}

impl From<(SharedString, Option<SharedString>)> for Texts {
    fn from((title, hint): (SharedString, Option<SharedString>)) -> Self {
        Self {
            title: Some(title),
            hint,
            ..Self::default()
        }
    }
}

/// Something that can be chosen. Its control goes below the text if there is no room beside it.
pub fn row(
    texts: impl Into<Texts>,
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
    texts: impl Into<Texts>,
    control: (AnyElement, Room),
    sizing: Sizing,
    theme: &Theme,
    window: &Window,
) -> Div {
    // As tall as one with a switch.
    let switch = match sizing {
        Sizing::Pointer => px(20.),
        Sizing::Touch => px(26.),
    };
    beside(
        icon,
        texts.into(),
        control,
        theme.font_sizes.base,
        theme,
        window,
    )
    .p_4()
    .min_h(switch + px(32.))
}

/// A [`row`] about something with an icon.
pub fn row_with_icon(
    icon: AnyElement,
    texts: (SharedString, Option<SharedString>),
    control: AnyElement,
    theme: &Theme,
    window: &Window,
) -> Div {
    let (base, control) = (theme.font_sizes.base, (control, Room::Own));
    beside(Some(icon), texts.into(), control, base, theme, window).p_4()
}

/// A [`row`] among those that another row opens. It is one step smaller, as its control should be.
pub fn nested_row(
    texts: (SharedString, Option<SharedString>),
    control: AnyElement,
    sizing: Sizing,
    theme: &Theme,
    window: &Window,
) -> Div {
    let button = match sizing {
        Sizing::Pointer => px(28.),
        Sizing::Touch => px(32.),
    };
    let control = (control, Room::Own);
    beside(
        None,
        texts.into(),
        control,
        theme.font_sizes.sm,
        theme,
        window,
    )
    .px_4()
    .py_2()
    .min_h(button + px(16.))
}

/// An icon that tells more about what it stands beside.
fn info_tip((name, text): (Name, &'static str), about: &str, theme: &Theme) -> Control {
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(format!("About {about}"))
        .p_1()
        .ml(px(-4.))
        .child(
            Icon::Info
                .draw(icon::SM, Sizing::Pointer)
                .text_color(theme.colors.foreground_muted),
        );
    let size = theme.font_sizes.base;
    let text = div()
        .text_size(size)
        .line_height(size * 1.4)
        .text_color(theme.colors.foreground)
        .child(text);
    Control::new(name, button, Ring::Around(radius::MD)).info(text)
}

fn beside(
    icon: Option<AnyElement>,
    texts: Texts,
    (control, room): (AnyElement, Room),
    base: Pixels,
    theme: &Theme,
    window: &Window,
) -> Div {
    let Texts {
        title,
        info,
        hint,
        problem,
        note,
    } = texts;
    let small = theme.font_sizes.sm;
    let has_title = title.is_some();
    let title = title.map(|title| {
        let info = info.map(|info| {
            // It is taller than the line, and hangs over it.
            div()
                .flex_none()
                .my(px(-4.))
                .child(info_tip(info, &title, theme))
        });
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .named(text_name(&title))
                    .min_w_0()
                    .text_size(base)
                    .line_height(line(base, window))
                    .text_color(theme.colors.foreground)
                    .child(title),
            )
            .children(info)
    });
    let least = if hint.is_some() || problem.is_some() || note.is_some() {
        120.
    } else {
        100.
    };
    let below = |text: SharedString| {
        div()
            .named(text_name(&text))
            .text_size(small)
            .line_height(line(small, window))
            .child(text)
    };
    let hint = hint.map(|hint| {
        let hint = below(hint).text_color(theme.colors.foreground_muted);
        if has_title { hint.mt_1() } else { hint }
    });
    let problem = problem.map(|why| {
        let color = theme.colors.signals.status_danger;
        below(why).role(Role::Alert).mt_1().text_color(color)
    });
    let mut text = div()
        .flex()
        .items_center()
        .flex_shrink(1.)
        .flex_basis(px(least))
        .min_w_0()
        .gap_3()
        .children(icon.map(|icon| div().flex_none().child(icon)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .children(title)
                .children(hint)
                .children(problem)
                .children(note),
        );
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
    div()
        .flex()
        .flex_wrap()
        .items_center()
        // What is lower than a switch stays at the top.
        .content_start()
        .justify_between()
        .gap_3()
        .child(text)
        .child(control)
}

/// What the line under the title of a row says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hint {
    Usual(SharedString),
    /// It is not known yet. The line has its place.
    Pending,
    /// Something is being done.
    Busy(SharedString),
    /// What went wrong.
    Wrong(SharedString),
}

impl<T: Into<SharedString>> From<T> for Hint {
    fn from(text: T) -> Self {
        Self::Usual(text.into())
    }
}

impl Hint {
    /// `row` is the name of the row.
    fn draw(self, row: &Name, theme: &Theme, window: &Window) -> Div {
        let (small, colors) = (theme.font_sizes.sm, &theme.colors);
        let (muted, wrong) = (colors.foreground_muted, colors.signals.status_danger);
        let text = |text: SharedString, color: Color| {
            div()
                .named(text_name(&text))
                .text_size(small)
                .line_height(line(small, window))
                .text_color(color)
                .child(text)
        };
        let marked = |mark: AnyElement, text: Stateful<Div>| {
            div()
                .mt_1()
                .flex()
                .items_center()
                .gap_1p5()
                .child(div().flex_none().child(mark))
                .child(text.min_w_0().truncate())
        };
        match self {
            Self::Usual(hint) => div().mt_1().child(text(hint, muted)),
            Self::Pending => {
                let place = div().w(px(128.)).h_full().rounded(radius::SM);
                let place = place.bg(colors.surface2);
                let place = pulsing(Name::of(row.as_str(), "pending"), place);
                let line = div().h(line(small, window)).py_0p5();
                div().mt_1().child(line.child(place))
            }
            Self::Busy(hint) => {
                let name = Name::of(row.as_str(), "busy");
                let turning = spinner_of(name, px(14.), muted).into_any_element();
                marked(turning, text(hint, muted))
            }
            Self::Wrong(hint) => {
                let dot = div().size_2().rounded(radius::FULL).bg(wrong);
                marked(dot.into_any_element(), text(hint, wrong))
            }
        }
    }
}

/// A control in a row that can be pressed. A press there is not one on the row.
fn apart(control: AnyElement) -> Div {
    div()
        .flex_none()
        .mr_3()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(control)
}

/// A row that shows and hides others below it, and has a control of its own.
pub struct Folding {
    pub name: Name,
    pub title: SharedString,
    pub hint: Hint,
    pub control: AnyElement,
    /// The rows below it, while they are to see.
    pub nested: Option<Vec<AnyElement>>,
    /// Shows or hides them.
    pub turn: Press,
}

pub fn folding_row(row: Folding, sizing: Sizing, theme: &Theme, window: &Window) -> Div {
    let Folding {
        name,
        title,
        hint,
        control,
        nested,
        turn,
    } = row;
    let colors = &theme.colors;
    let base = theme.font_sizes.base;
    let (foreground, muted) = (colors.foreground, colors.foreground_muted);
    let hint = hint.draw(&name, theme, window);
    let texts = div()
        .flex_1()
        .min_w_0()
        .mr_3()
        .child(
            div()
                .named(text_name(&title))
                .text_size(base)
                .line_height(line(base, window))
                .text_color(foreground)
                .child(title.clone()),
        )
        .child(hint);
    let control = apart(control);
    let arrow = if nested.is_some() {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let arrow = div().flex_none().mr(px(-4.)).child(
        arrow
            .draw(icon::SM, Sizing::Pointer)
            .text_color(muted)
            .group_hover(OPENING, move |icon| icon.text_color(foreground)),
    );
    let row = opening_row(name, title, None, Some(turn), Density::Page(sizing), theme);
    let row = row(vec![
        texts.into_any_element(),
        control.into_any_element(),
        arrow.into_any_element(),
    ]);
    let row = round(row, (true, nested.is_none()));
    let line = colors.border;
    let nested = nested.map(|nested| {
        let nested = nested.into_iter();
        div()
            .map(|nested| round(nested, (false, true)))
            .bg(colors.surface0)
            .children(nested.map(|row| div().border_t_1().border_color(line).child(row)))
    });
    div().child(row).children(nested)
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
    pub hint: Option<Hint>,
    pub icon: Option<AnyElement>,
    /// Before the summary.
    pub control: Option<AnyElement>,
    /// What is chosen there.
    pub summary: Option<SharedString>,
    pub summary_icon: Option<AnyElement>,
    /// What a screen reader says, if that is not the label with the summary.
    pub spoken: Option<SharedString>,
    /// The detail is below it, and the arrow points there.
    pub is_open: bool,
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
    let base = theme.font_sizes.base;
    let (foreground, muted) = (theme.colors.foreground, theme.colors.foreground_muted);
    let Detail {
        label,
        hint,
        icon,
        control,
        summary,
        summary_icon,
        spoken,
        is_open,
    } = detail;
    let spoken = spoken.unwrap_or_else(|| match &summary {
        Some(summary) => format!("{label}, {summary}").into(),
        None => label.clone(),
    });
    let has_hint = hint.is_some();
    let label = div()
        .named(text_name(&label))
        .text_size(base)
        .line_height(line(base, window))
        .text_color(foreground)
        .child(label);
    let hint = hint.map(|hint| hint.draw(&name, theme, window));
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
    let arrow = if is_open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let arrow = open.is_some().then(|| {
        div().flex_none().mr(px(-4.)).child(
            arrow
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
    let control = control.map(|control| apart(control).into_any_element());
    let parts = [text.into_any_element()].into_iter().chain(control);
    row(parts.chain([end.into_any_element()]).collect())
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
