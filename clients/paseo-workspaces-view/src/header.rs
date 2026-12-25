//! What stands above an open workspace: its title, the project that it belongs to, and its scripts.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, FontWeight, Pixels, SharedString, Stateful, Window, div, px};
use paseo_ui::font::line_height;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, Theme, radius};
use paseo_workspaces::Heading;

use crate::names;
use crate::scripts::ScriptsView;
use crate::sizes::Sizes;

pub struct HeaderView {
    /// `None` until the daemon has told of the workspace.
    heading: Option<Heading>,
    scripts: Entity<ScriptsView>,
}

impl HeaderView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let scripts = cx.new(ScriptsView::new);
        cx.observe(&scripts, |_, _, cx| cx.notify()).detach();
        Self {
            heading: None,
            scripts,
        }
    }

    /// Their button, which says what the user wants of them.
    pub fn scripts(&self) -> &Entity<ScriptsView> {
        &self.scripts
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
        let place = div().size_full().flex().items_center();
        // On a phone, the original has them in a menu of the header, which does not exist here yet.
        let has_scripts = sizing == Sizing::Pointer && !self.scripts.read(cx).is_empty();
        let scripts = has_scripts.then(|| {
            let scripts = div().flex_none().ml_auto().pl_2();
            scripts.child(self.scripts.clone())
        });
        let Some(heading) = &self.heading else {
            return place.child(missing(width, theme)).children(scripts);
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
        let lines = div().min_w_0().flex();
        let lines = match sizing {
            Sizing::Pointer => lines.items_center().gap_2().child(title).children(project),
            Sizing::Touch => lines
                .flex_1()
                .flex_col()
                .child(title)
                .children(project.map(|project| div().flex().child(project))),
        };
        place.child(lines).children(scripts)
    }
}
