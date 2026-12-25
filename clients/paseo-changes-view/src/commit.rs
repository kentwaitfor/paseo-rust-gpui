//! Everything that a commit changed, in a tab of its own.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, EventEmitter, SharedString, Subscription, Window, div};
use paseo_changes::File;
use paseo_content::diff::Arrangement;
use paseo_ui::content::{Choices, Diffs, DiffsEvent};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Viewport;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toolbar::{End, controls, lead, toolbar, toolbar_button};

use crate::body::page;
use crate::names;
use crate::panel::Preferences;
use crate::text_menu::TextMenu;

/// How a commit looks to somebody who came for its files.
#[derive(Debug, Clone, Default)]
pub enum CommitTold {
    #[default]
    Loading,
    /// The daemon is too old for it.
    Unsupported,
    Failed,
    /// Those that are known. More may come.
    Files(Vec<Arc<File>>),
}

/// The user likes to see changes this way from now on.
pub struct Preferred(pub Preferences);

pub struct CommitPanel {
    told: CommitTold,
    preferences: Preferences,
    diffs: Entity<Diffs>,
    menu: Entity<TextMenu>,
    _hearing: Subscription,
}

impl EventEmitter<Preferred> for CommitPanel {}

impl CommitPanel {
    pub fn new(look: Choices, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let diffs = cx.new(|cx| Diffs::new(vec![], look, cx).unfoldable());
        let menu = cx.new(|cx| TextMenu::new(diffs.clone(), cx));
        Self {
            told: CommitTold::default(),
            preferences: Preferences::default(),
            _hearing: cx.subscribe_in(&diffs, window, |panel, _, event, window, cx| {
                if let DiffsEvent::TextMenu { at } = event {
                    panel.menu.update(cx, |menu, cx| menu.open(*at, window, cx));
                }
            }),
            diffs,
            menu,
        }
    }

    pub fn tell(&mut self, told: CommitTold, cx: &mut Context<Self>) {
        let files = match &told {
            CommitTold::Files(files) => files.clone(),
            _ => vec![],
        };
        self.diffs
            .update(cx, |diffs, cx| diffs.set_files(files, cx));
        self.told = told;
        cx.notify();
    }

    pub fn set_preferences(&mut self, preferences: Preferences, cx: &mut Context<Self>) {
        if self.preferences != preferences {
            self.preferences = preferences;
            self.diffs
                .update(cx, |diffs, cx| diffs.set_wraps(preferences.wraps, cx));
            cx.notify();
        }
    }

    fn content(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let muted = theme.colors.foreground_muted;
        let says = |name: Name, text: &'static str, color| {
            page()
                .named(name)
                .px_6()
                .child(
                    div()
                        .text_size(size)
                        .line_height(line_height(size, window))
                        .text_center()
                        .text_color(color)
                        .child(SharedString::from(text)),
                )
                .into_any_element()
        };
        match &self.told {
            CommitTold::Loading => says(names::COMMIT_LOADING, "Loading...", muted),
            CommitTold::Unsupported => says(
                names::COMMIT_UNSUPPORTED,
                "Update the host to view commit diffs.",
                muted,
            ),
            CommitTold::Failed => says(
                names::COMMIT_FAILED,
                "Failed to load diff",
                theme.colors.destructive,
            ),
            CommitTold::Files(files) if files.is_empty() => {
                says(names::COMMIT_EMPTY, "No changes", muted)
            }
            CommitTold::Files(_) => self.diffs.clone().into_any_element(),
        }
    }
}

impl Render for CommitPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = window.viewport_size();
        let is_compact = Viewport::new(area.width.into(), area.height.into()).is_compact();
        // Neither a phone nor a narrow window has two sides.
        let has_sides = !is_compact && !cfg!(target_os = "ios");
        let arrangement = match has_sides {
            true => self.preferences.arrangement,
            false => Arrangement::Unified,
        };
        self.diffs
            .update(cx, |diffs, cx| diffs.set_arrangement(arrangement, cx));
        let sizing = sizing(window, cx);
        let bar = has_sides.then(|| {
            let (icon, label, other) = match arrangement {
                Arrangement::Unified => (
                    Icon::Columns,
                    "Switch to side-by-side diff",
                    Arrangement::Split,
                ),
                Arrangement::Split => (
                    Icon::AlignJustify,
                    "Switch to unified diff",
                    Arrangement::Unified,
                ),
            };
            let press = cx.listener(move |panel, _, _, cx| {
                let preferences = Preferences {
                    arrangement: other,
                    ..panel.preferences
                };
                panel.set_preferences(preferences, cx);
                cx.emit(Preferred(preferences));
            });
            let theme = cx.theme();
            let button = toolbar_button((names::COMMIT_LAYOUT, label), icon, sizing, theme)
                .on_click(Box::new(press));
            toolbar(names::COMMIT_TOOLBAR, End::Icon, sizing, theme)
                .child(lead())
                .child(controls().child(button))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(bar)
            .child(div().flex_1().min_h_0().child(self.content(window, cx)))
            .child(self.menu.clone())
    }
}
