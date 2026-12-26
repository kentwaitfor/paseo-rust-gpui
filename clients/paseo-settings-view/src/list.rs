//! The list of the pages.

use gpui::prelude::*;
use gpui::{Div, MouseButton, Role, SharedString, Stateful, Window, div, px};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::shell::Room;
use paseo_ui::theme::{Theme, icon, radius};

use crate::host::{Host, status_icon};
use crate::hosts::ENABLE_DAEMON;
use crate::names;
use crate::page::{AppPage, HostPage, Page};
use paseo_ui::card::line;

/// The groups of the list. A press on a row gives its page to `open`. Without a host there is only
/// what turns on the daemon of the desktop app, if it has one.
pub(crate) fn groups(
    open_page: Option<Page>,
    host: Result<&Host, Option<Press>>,
    open: impl Fn(Page) -> Press,
    has_keyboard: bool,
    room: &Room,
    theme: &Theme,
    window: &Window,
) -> [Div; 2] {
    let look = Look {
        room,
        theme,
        window,
    };
    let row = |page: Page, name, icon| {
        let is_open = open_page == Some(page);
        look.row(name, page.label(), icon, is_open)
            .on_click(open(page))
    };
    let app = AppPage::ALL
        .iter()
        .filter(|page| has_keyboard || **page != AppPage::Shortcuts)
        .map(|own| row(Page::App(*own), names::app_page(*own), own.icon()));
    let app = look.group(Some("This device"), app);
    let host = match host {
        Ok(host) => host,
        Err(enable) => {
            let add = look.row(names::ADD_HOST, "Add host", Icon::Plus, false);
            let enable = enable.map(|press| {
                look.row(names::ENABLE_DAEMON, ENABLE_DAEMON, Icon::Server, false)
                    .on_click(press)
            });
            return [app, look.group(None, std::iter::once(add).chain(enable))];
        }
    };
    let pages = HostPage::ALL
        .iter()
        .filter(|page| host.has_mcp_server || **page != HostPage::McpServer)
        .map(|own| row(Page::Host(*own), names::host_page(*own), own.icon()));
    let rows = std::iter::once(look.host(host)).chain(pages);
    [app, look.group(Some("Host"), rows)]
}

/// The row at the top of a wide window that leaves the settings.
pub(crate) fn back(on_click: Press, theme: &Theme, window: &Window) -> Div {
    let size = theme.font_sizes.base;
    let (muted, foreground) = (theme.colors.foreground_muted, theme.colors.foreground);
    let (hovered, pressed) = (
        theme.colors.surface_sidebar_hover,
        theme.colors.surface_sidebar_selected,
    );
    let row = div()
        .named(names::BACK_TO_WORKSPACE)
        .group("settings-back")
        .role(Role::Button)
        .aria_label("Back")
        .min_h(px(28.))
        .px_2()
        .flex()
        .items_center()
        .gap_2()
        .rounded(radius::LG)
        .text_size(size)
        .line_height(line(size, window))
        .text_color(muted)
        .hover(move |row| row.bg(hovered).text_color(foreground))
        .active(move |row| row.bg(pressed))
        // The line around it moves the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            Icon::ArrowLeft
                .draw(icon::MD, Sizing::Pointer)
                .text_color(muted)
                .group_hover("settings-back", move |icon| icon.text_color(foreground)),
        )
        .child(div().named(names::text("back")).child("Back"));
    div()
        .h(px(36.))
        .flex_none()
        .px_2()
        .flex()
        .flex_col()
        .justify_center()
        .border_b_1()
        .border_color(theme.colors.border)
        .child(
            Control::new(names::BACK_TO_WORKSPACE, row, Ring::Around(radius::LG))
                .on_click(on_click),
        )
}

struct Look<'a> {
    room: &'a Room,
    theme: &'a Theme,
    window: &'a Window,
}

impl Look<'_> {
    fn group(&self, title: Option<&'static str>, rows: impl IntoIterator<Item = Control>) -> Div {
        let is_compact = self.room.is_compact;
        let size = self.theme.font_sizes.base;
        let title = title.map(|title| {
            div()
                .py_1()
                .px(if is_compact { px(16.) } else { px(8.) })
                .text_size(size)
                .line_height(line(size, self.window))
                .text_color(self.theme.colors.foreground_extra_muted)
                .child(
                    div()
                        .flex()
                        .child(div().named(names::text(title)).child(title)),
                )
        });
        // GPUI doesn't cut what is inside of round corners, so the rows at the ends are round.
        let mut rows: Vec<_> = rows.into_iter().collect();
        if is_compact {
            let round = radius::XL2;
            if let Some(first) = rows.first_mut() {
                let corners = &mut first.style().corner_radii;
                (corners.top_left, corners.top_right) = (Some(round.into()), Some(round.into()));
            }
            if let Some(last) = rows.last_mut() {
                let corners = &mut last.style().corner_radii;
                (corners.bottom_left, corners.bottom_right) =
                    (Some(round.into()), Some(round.into()));
            }
        }
        div()
            .py_2()
            .px_2()
            .flex()
            .flex_col()
            .gap(if is_compact { px(4.) } else { px(2.) })
            .children(title)
            .child(div().flex().flex_col().gap(px(2.)).children(rows))
    }

    fn row(&self, name: Name, label: &'static str, icon: Icon, is_open: bool) -> Control {
        let colors = &self.theme.colors;
        let color = if is_open {
            colors.foreground
        } else {
            colors.foreground_muted
        };
        let size = match self.room.sizing {
            Sizing::Touch => icon::TOUCH_MD,
            Sizing::Pointer => icon::MD,
        };
        let row = self
            .line(name.clone(), label.into(), is_open)
            .aria_selected(is_open)
            .gap(if self.room.is_compact {
                px(12.)
            } else {
                px(8.)
            })
            .child(icon.draw(size, self.room.sizing).text_color(color))
            .child(self.label(names::text(name.as_str()), label.into(), color));
        self.control(name, row)
    }

    fn host(&self, host: &Host) -> Control {
        let colors = &self.theme.colors;
        let behind = if self.room.is_compact {
            colors.surface1
        } else {
            colors.surface_sidebar
        };
        let label = self.label(
            names::text(names::HOST.as_str()),
            host.label.clone(),
            colors.foreground,
        );
        let row = self
            .line(names::HOST, "Switch host".into(), false)
            .gap_2()
            .child(status_icon(host, behind, self.room.sizing, self.theme))
            .child(label)
            .child(
                Icon::ChevronDown
                    .draw(icon::SM, self.room.sizing)
                    .text_color(colors.foreground_muted),
            );
        self.control(names::HOST, row)
    }

    fn line(&self, name: Name, label: SharedString, is_open: bool) -> Stateful<Div> {
        let colors = &self.theme.colors;
        let (hovered, pressed) = (
            colors.surface_sidebar_hover,
            colors.surface_sidebar_selected,
        );
        let ground = match () {
            () if is_open => pressed,
            () if self.room.is_compact => colors.surface1,
            () => Color::TRANSPARENT,
        };
        let row = div()
            .named(name)
            .role(Role::Button)
            .aria_label(label)
            .flex()
            .items_center()
            .py_1()
            .bg(ground)
            .when(!is_open, |row| row.hover(move |row| row.bg(hovered)))
            .active(move |row| row.bg(pressed));
        if self.room.is_compact {
            row.min_h(px(52.)).px_4()
        } else {
            let height = match self.room.sizing {
                Sizing::Touch => px(44.),
                Sizing::Pointer => px(28.),
            };
            row.min_h(height).px_2().rounded(radius::LG)
        }
    }

    fn label(&self, name: Name, label: SharedString, color: Color) -> Div {
        let sizes = &self.theme.font_sizes;
        let size = if self.room.is_compact {
            sizes.lg
        } else {
            sizes.base
        };
        div().flex_1().min_w_0().child(
            div()
                .named(name)
                .truncate()
                .text_size(size)
                .line_height(line(size, self.window))
                .text_color(color)
                .child(label),
        )
    }

    fn control(&self, name: Name, row: Stateful<Div>) -> Control {
        let ring = if self.room.is_compact {
            Ring::Inside(px(0.))
        } else {
            Ring::Around(radius::LG)
        };
        Control::new(name, row, ring)
    }
}
