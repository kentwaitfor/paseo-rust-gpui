//! The page of changes, or why there is none.

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, Context, Div, Entity, EventEmitter, Role, SharedString, Window, div, px,
};
use paseo_changes::Comparison;
use paseo_ui::button::ghost_button;
use paseo_ui::content::Diffs;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::Named;
use paseo_ui::pointer::sizing;
use paseo_ui::theme::{ActiveTheme, icon};

use crate::names;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Says {
    /// The changes.
    Nothing,
    /// Nobody knows yet whether the folder is in Git.
    Checking,
    NotGit,
    Loading,
    TooLarge,
    Failed(SharedString),
    /// There are changes in the other comparison, if there is one.
    Empty(Option<Comparison>),
}

const EMPTY: &str = "No changes to display";

/// Somebody wants to see this comparison instead.
pub struct Switched(pub Comparison);

pub struct Body {
    diffs: Entity<Diffs>,
    says: Says,
    /// What floats over all of it.
    over: Option<AnyView>,
}

impl EventEmitter<Switched> for Body {}

impl Body {
    pub fn new(diffs: Entity<Diffs>) -> Self {
        Self {
            diffs,
            says: Says::Checking,
            over: None,
        }
    }

    pub fn float(&mut self, over: impl Into<AnyView>, cx: &mut Context<Self>) {
        self.over = Some(over.into());
        cx.notify();
    }

    pub fn say(&mut self, says: Says, cx: &mut Context<Self>) {
        if self.says != says {
            self.says = says;
            cx.notify();
        }
    }
}

impl Render for Body {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (size, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let text = |text: SharedString| {
            div()
                .text_size(size)
                .line_height(line_height(size, window))
                .text_color(theme.colors.foreground_muted)
                .child(text)
        };
        let ring = || {
            let color = theme.colors.foreground_muted;
            spinner(names::LOADING, SpinnerSize::Large, color)
        };
        let content: AnyElement = match &self.says {
            Says::Nothing => self.diffs.clone().into_any_element(),
            Says::Checking => page()
                .gap_4()
                .child(ring())
                .child(text("Checking repository...".into()))
                .into_any_element(),
            Says::Loading => page().child(ring()).into_any_element(),
            Says::NotGit => page()
                .named(names::NOT_GIT)
                .child(text("Not a git repository".into()))
                .into_any_element(),
            Says::Failed(message) => page()
                .named(names::MESSAGE)
                .role(Role::Label)
                .aria_label(message.clone())
                .px_6()
                .child(
                    text(message.clone())
                        .text_color(theme.colors.destructive)
                        .text_center(),
                )
                .into_any_element(),
            Says::TooLarge => {
                let sizing = sizing(window, cx);
                let words = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .max_w(px(360.))
                    .text_center()
                    .child(
                        text("This diff is too large to preview".into())
                            .text_color(theme.colors.foreground),
                    )
                    .child(
                        text("Narrow the comparison to preview it here".into())
                            .text_size(small)
                            .line_height(line_height(small, window)),
                    );
                page()
                    .named(names::TOO_LARGE)
                    .gap_3()
                    .px_6()
                    .child(
                        Icon::FileWarning
                            .draw(icon::LG, sizing)
                            .text_color(theme.colors.foreground_muted),
                    )
                    .child(words)
                    .into_any_element()
            }
            Says::Empty(other) => {
                let button = other.map(|other| {
                    let label = match other {
                        Comparison::Uncommitted => "See uncommitted changes",
                        Comparison::Base | Comparison::All => "See committed changes",
                    };
                    let press = cx.listener(move |_, _, _, cx| cx.emit(Switched(other)));
                    ghost_button((names::SWITCH, label), sizing(window, cx), window, theme)
                        .on_click(Box::new(press))
                });
                page()
                    .named(names::MESSAGE)
                    .role(Role::Group)
                    .aria_label(EMPTY)
                    .gap_2()
                    .child(text(EMPTY.into()))
                    .children(button)
                    .into_any_element()
            }
        };
        div()
            .relative()
            .size_full()
            .child(content)
            .children(self.over.clone())
    }
}

pub(crate) fn page() -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .pt(px(64.))
}
