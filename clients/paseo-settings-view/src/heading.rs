//! What stands above the content: the title of a page that belongs to another one, and groups of
//! sections.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, FontWeight, Role, SharedString, Window, div, px};
use paseo_ui::card::{Beside, line, text_name};
use paseo_ui::control::{Control, Press, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon, radius};

/// The page that this one opened from.
pub(crate) struct Parent {
    pub(crate) name: Name,
    pub(crate) label: &'static str,
    /// What a screen reader says for the way back.
    pub(crate) spoken: &'static str,
    pub(crate) back: Press,
}

/// What the page is about.
pub(crate) struct Subject {
    pub(crate) name: Name,
    pub(crate) label: SharedString,
    pub(crate) icon: Option<AnyElement>,
    /// Right after the name.
    pub(crate) end: Option<AnyElement>,
}

/// In a wide window, it names the parent first. In a narrow one, the header of the window has the
/// way back.
pub(crate) fn heading(
    parent: Parent,
    subject: Option<Subject>,
    is_compact: bool,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let size = if is_compact {
        theme.font_sizes.base
    } else {
        theme.font_sizes.xl4
    };
    let (muted, foreground) = (theme.colors.foreground_muted, theme.colors.foreground);
    let words = div()
        .flex()
        .items_center()
        .ml_1()
        .text_size(size)
        .line_height(line(size, window))
        .font_weight(FontWeight::MEDIUM);
    let has_subject = subject.is_some();
    let subject = subject.map(|subject| {
        let name = div()
            .named(subject.name)
            .min_w_0()
            .truncate()
            .text_color(foreground)
            .child(subject.label);
        let icon = subject.icon.map(|icon| div().flex_none().child(icon));
        let end = subject.end.map(|end| div().flex_none().child(end));
        (icon, name, end)
    });
    let (icon, name, end) = subject.map_or((None, None, None), |(icon, name, end)| {
        (icon, Some(name), end)
    });
    if is_compact {
        return if has_subject {
            words
                .gap_3()
                .mb_4()
                .children(icon)
                .children(name)
                .children(end)
        } else {
            div()
        };
    }
    let back = div()
        .named(parent.name.clone())
        .role(Role::Button)
        .aria_label(parent.spoken)
        .flex_none()
        .text_color(muted)
        .hover(move |back| back.text_color(foreground))
        .child(parent.label);
    let back = Control::new(parent.name, back, Ring::Around(radius::BASE)).on_click(parent.back);
    let chevron = has_subject.then(|| {
        Icon::ChevronRight
            .draw(icon::LG, Sizing::Pointer)
            .text_color(muted)
    });
    words
        .gap_2()
        .mb_6()
        .child(back)
        .children(chevron)
        .children(icon)
        .children(name)
        .children(end)
}

/// Several sections about one thing.
pub(crate) fn group(
    title: &'static str,
    beside: Beside,
    content: impl IntoElement,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.base;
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
    let title = div()
        .named(text_name(title))
        .text_size(size)
        .line_height(line(size, window))
        .text_color(theme.colors.foreground)
        .child(title);
    // It makes the line no higher.
    let end = beside
        .end
        .map(|end| div().h_0().flex().items_center().child(end));
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .mb_4()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .children(beside.icon)
                .child(title)
                .children(info),
        )
        .children(end);
    div().mb_8().child(header).child(content)
}

/// Opens a page of Paseo's site, for the end of a title. `more` tells about it.
pub(crate) fn link(
    name: Name,
    label: &'static str,
    page: &'static str,
    more: Option<&'static str>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    link_saying(name, (label, label), page, more, window, cx)
}

/// A [`link`] with another text for those who hear it.
pub(crate) fn link_saying(
    name: Name,
    (label, spoken): (&'static str, &'static str),
    page: &'static str,
    more: Option<&'static str>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    const DOCS: &str = "docs-link";
    let theme = cx.theme();
    let size = theme.font_sizes.sm;
    let (muted, foreground) = (theme.colors.foreground_muted, theme.colors.foreground);
    let arrow = Icon::ArrowUpRight
        .draw(icon::XS, Sizing::Pointer)
        .text_color(muted)
        .group_hover(DOCS, move |icon| icon.text_color(foreground));
    let link = div()
        .named(name.clone())
        .group(DOCS)
        .role(Role::Link)
        .aria_label(spoken)
        .flex()
        .items_center()
        .gap_1()
        .text_size(size)
        .line_height(line(size, window))
        .text_color(muted)
        .hover(move |link| link.text_color(foreground))
        .child(label)
        .child(arrow);
    let mut link = Control::new(name, link, Ring::Around(radius::BASE))
        .on_click(Box::new(move |_, _, cx| cx.open_url(page)));
    if let Some(more) = more {
        let mut tip = Tooltip::new(more, Side::Top);
        tip.delay = Duration::ZERO;
        link = link.tooltip(tip);
    }
    // As far from the edge as the title is on the other side.
    div().mr_1().child(link).into_any_element()
}
