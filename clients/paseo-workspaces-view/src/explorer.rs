//! The row with the tabs of the explorer.

use gpui::prelude::*;
use gpui::{Context, Div, EventEmitter, MouseButton, Role, SharedString, Window, div, px};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_workspaces::ExplorerView;

use crate::names;
use crate::sizes::Sizes;
use crate::tabs::{SPARE, text_width};

/// Of the bar that stands for a title.
const LOADING: f32 = 96.;

pub(crate) fn loading(color: Color) -> Div {
    let bar = div().w(px(LOADING)).min_w_0().h(px(10.));
    bar.rounded(radius::FULL).bg(color).opacity(0.9)
}

/// The user goes to this tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chosen(pub ExplorerView);

/// Those for a new tab and for closing one are still to come.
#[derive(Default)]
pub struct ExplorerRow {
    views: Vec<ExplorerView>,
    selected: Option<ExplorerView>,
    request: RequestTitle,
}

/// What the tab of the pull request says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RequestTitle {
    #[default]
    Loading,
    None,
    Number(u64),
}

impl EventEmitter<Chosen> for ExplorerRow {}

impl ExplorerRow {
    pub fn show(
        &mut self,
        views: Vec<ExplorerView>,
        selected: Option<ExplorerView>,
        request: RequestTitle,
        cx: &mut Context<Self>,
    ) {
        if (&self.views, self.selected, self.request) != (&views, selected, request) {
            (self.views, self.selected, self.request) = (views, selected, request);
            cx.notify();
        }
    }

    fn draw_tab(&self, view: ExplorerView, window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let colors = &theme.colors;
        let name = names::explorer_tab(view);
        let group = SharedString::from(name.as_str().to_owned());
        let (title, glyph) = match view {
            ExplorerView::Files => ("Files".into(), Icon::Files),
            ExplorerView::Changes => ("Changes".into(), Icon::FileDiff),
            ExplorerView::PullRequest => {
                let title: SharedString = match self.request {
                    RequestTitle::Loading => "Loading...".into(),
                    RequestTitle::None => "Pull request".into(),
                    RequestTitle::Number(number) => number.to_string().into(),
                };
                (title, Icon::GitPullRequest)
            }
        };
        let is_loading = view == ExplorerView::PullRequest && self.request == RequestTitle::Loading;
        let is_selected = self.selected == Some(view);
        let (hovered, foreground) = (colors.surface_hover, colors.foreground);
        let color = match is_selected {
            true => foreground,
            false => colors.foreground_muted,
        };
        let base = theme.font_sizes.base;
        // As the tabs of the main area: padding, icon, space, title.
        let letters = match is_loading {
            true => LOADING,
            false => f32::from(text_width(&title, base, window).round()),
        };
        let width = 8. + f32::from(icon::SM) + 4. + letters + SPARE + 8.;
        let height = match Sizes::new(window, cx).sizing {
            Sizing::Pointer => 28.,
            Sizing::Touch => 32.,
        };
        let icon = glyph.draw(icon::SM, Sizing::Pointer).text_color(color);
        let text = div()
            // Without a name, GPUI does not color its letters under a mouse.
            .named(Name::of(name.as_str(), "title"))
            .text_size(base)
            .line_height(line_height(base, window))
            .text_color(color)
            .whitespace_nowrap()
            .group_hover(group.clone(), move |text| text.text_color(foreground))
            .child(title.clone());
        let button = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(title)
            .aria_selected(is_selected)
            .group(group.clone())
            .flex_none()
            .mx(px(2.))
            .w(px(width))
            .h(px(height))
            .px_2()
            .rounded(radius::MD)
            .flex()
            .items_center()
            .gap_1()
            .map(|button| match is_selected {
                true => button.bg(colors.surface_selected),
                false => button.hover(move |button| button.bg(hovered)),
            })
            // The row moves the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(icon.group_hover(group, move |icon| icon.text_color(foreground)))
            .child(match is_loading {
                true => loading(colors.surface3).into_any_element(),
                false => text.into_any_element(),
            });
        let press = cx.listener(move |_, _, _, cx| cx.emit(Chosen(view)));
        Control::new(name, button, Ring::Around(radius::MD)).on_click(Box::new(press))
    }
}

impl Render for ExplorerRow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = self.views.iter();
        let tabs = tabs.map(|view| self.draw_tab(*view, window, cx));
        div()
            .named(names::EXPLORER_TABS)
            .size_full()
            .overflow_x_scroll()
            .flex()
            .items_center()
            .px_1()
            .children(tabs.collect::<Vec<_>>())
    }
}
