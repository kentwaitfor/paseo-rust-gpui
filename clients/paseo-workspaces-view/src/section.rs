//! The headers of the two sections of the list.

use gpui::prelude::*;
use gpui::{AnyElement, App, Role, div, px};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::ActiveTheme;

use crate::names;
use crate::sizes::{END, LINE, PADDING, Sizes};

pub(crate) struct Header {
    pub(crate) name: Name,
    pub(crate) title: &'static str,
    pub(crate) is_folded: bool,
    /// Another section is above it.
    pub(crate) is_later: bool,
    /// It is closed, and nothing of it is to see.
    pub(crate) is_empty: bool,
    /// A button at its end.
    pub(crate) action: Option<AnyElement>,
}

/// It reaches over the space that the list leaves beside its rows.
pub(crate) fn header(header: Header, fold: Press, sizes: Sizes, cx: &App) -> Control {
    let theme = cx.theme();
    let group = header.name.as_str().to_owned();
    let rule = if header.is_later {
        sizes.rule()
    } else {
        px(0.)
    };
    let (foreground, pressed) = (
        theme.colors.foreground,
        theme.colors.surface_sidebar_selected,
    );
    let chevron = if header.is_folded {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    let chevron = div()
        .named(names::section_chevron(&header.name))
        .flex_none()
        .relative()
        // The middle of small letters is lower than that of the line.
        .top(px(1.))
        .when(!sizes.shows_all(), |chevron| {
            chevron
                .opacity(0.)
                .group_hover(group.clone(), |chevron| chevron.opacity(1.))
        })
        .child(
            chevron
                .draw(sizes.tiny_icon(), sizes.sizing)
                .text_color(theme.colors.foreground_extra_muted),
        );
    let title = div()
        .named(names::section_title(&header.name))
        .min_w_0()
        .truncate()
        .text_color(theme.colors.foreground_muted)
        .when(!sizes.shows_all(), |title| {
            title.group_hover(group.clone(), move |title| title.text_color(foreground))
        })
        .child(header.title);
    let element = div()
        .group(group.clone())
        .named(header.name.clone())
        .role(Role::Button)
        .aria_label(header.title)
        .aria_expanded(!header.is_folded)
        .flex_none()
        .h(sizes.above_title() + LINE + sizes.below_title())
        .mt(rule)
        .pt(sizes.above_title())
        .pb(sizes.below_title())
        .mx(-PADDING)
        .pl(PADDING * 2.)
        .pr(PADDING + END)
        .when(header.is_empty, |header| header.mb(sizes.below_closed()))
        .flex()
        .items_center()
        .gap_2()
        .text_size(theme.font_sizes.sm)
        .line_height(LINE)
        .active(move |header| header.bg(pressed))
        .on_click(fold)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(title)
                .child(chevron),
        )
        .children(header.action);
    Control::new(header.name, element, Ring::Around(px(0.)))
}
