//! What stands above an open workspace: its title, and the project that it belongs to.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, FontWeight, Pixels, SharedString, Stateful, Window, div, px};
use paseo_ui::font::line_height;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, Theme, radius};
use paseo_workspaces::Heading;

use crate::names;
use crate::sizes::Sizes;
use crate::switcher::SwitcherView;

pub struct HeaderView {
    /// `None` until the daemon has told of the workspace.
    heading: Option<Heading>,
    /// Behind the title, in a narrow window.
    switcher: Entity<SwitcherView>,
}

impl HeaderView {
    pub fn new(switcher: Entity<SwitcherView>) -> Self {
        Self {
            heading: None,
            switcher,
        }
    }

    pub fn show(&mut self, heading: Option<Heading>, cx: &mut Context<Self>) {
        if self.heading != heading {
            self.heading = heading;
            cx.notify();
        }
    }
}

fn line(text: &str, size: Pixels, window: &Window) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(size)
        .line_height(line_height(size, window))
        .child(SharedString::from(text))
}

fn missing(width: Pixels, theme: &Theme) -> Stateful<Div> {
    div()
        .named(names::HEADER_LOADING)
        .w(width)
        .max_w_full()
        .h(px(22.))
        .rounded(radius::FULL)
        .bg(theme.colors.surface3)
        .opacity(0.25)
}

impl Render for HeaderView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let sizing = Sizes::new(window, cx).sizing;
        let (weight, width, project_size) = match sizing {
            Sizing::Pointer => (FontWeight::LIGHT, px(220.), theme.font_sizes.base),
            Sizing::Touch => (FontWeight::MEDIUM, px(140.), theme.font_sizes.sm),
        };
        let switcher = (sizing == Sizing::Touch).then(|| self.switcher.clone());
        // The switcher is always at the end, whatever the title needs.
        let place = |title: Div| {
            let title = title.when(switcher.is_some(), |title| title.flex_1());
            let place = div().size_full().flex().items_center().gap_2();
            place.child(title.min_w_0()).children(switcher)
        };
        let Some(heading) = &self.heading else {
            return place(div().child(missing(width, theme)));
        };
        let title = line(&heading.title, theme.font_sizes.base, window)
            .named(names::HEADER_TITLE)
            .font_weight(weight)
            .text_color(theme.colors.foreground);
        // Beside the title it would only repeat it. Below it, the original shows it anyway.
        let shows_project = sizing == Sizing::Touch || heading.is_project_news();
        let project = heading.project.as_deref().filter(|_| shows_project);
        let project = project.map(|project| {
            line(project, project_size, window)
                .named(names::HEADER_PROJECT)
                .text_color(theme.colors.foreground_muted)
        });
        let lines = div().flex();
        place(match sizing {
            Sizing::Pointer => lines.items_center().gap_2().child(title).children(project),
            Sizing::Touch => lines
                .flex_col()
                .child(title)
                .children(project.map(|project| div().flex().child(project))),
        })
    }
}
