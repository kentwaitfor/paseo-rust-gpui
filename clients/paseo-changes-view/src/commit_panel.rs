//! What one commit changed, in a tab of its own.

use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Role, Subscription, Window, div, px};
use paseo_changes::CommitDiff;
use paseo_content::diff::Arrangement;
use paseo_ui::button::{Place, icon_button};
use paseo_ui::content::{Choices, Diffs, DiffsEvent};
use paseo_ui::control::Tooltip;
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Viewport;
use paseo_ui::menu::Menu;
use paseo_ui::names::Named;
use paseo_ui::pointer::sizing;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toolbar::{End, toolbar};

use crate::names;
use crate::panel::Preferences;
use crate::text_menu::{self, TextAction};

/// What the panel is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitSays {
    /// Nobody knows where the folder of the workspace is.
    NoFolder,
    Commit(CommitDiff),
}

/// Keep this, and set it in the other panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferred(pub Preferences);

/// It has the color of what it is in.
pub struct CommitPanel {
    says: CommitSays,
    preferences: Preferences,
    diffs: Entity<Diffs>,
    text_menu: Entity<Menu<TextAction>>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<Preferred> for CommitPanel {}

impl CommitPanel {
    pub fn new(look: Choices, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let diffs = cx.new(|cx| Diffs::new(vec![], look, cx).unfoldable());
        let text_menu = cx.new(text_menu::menu);
        let subscriptions = [
            text_menu::hear(&text_menu, &diffs, cx),
            cx.subscribe_in(&diffs, window, |panel, diffs, event, window, cx| {
                if let DiffsEvent::TextMenu { at } = event {
                    text_menu::open(&panel.text_menu, diffs, *at, window, cx);
                }
            }),
        ];
        Self {
            says: CommitSays::Commit(CommitDiff::Loading),
            preferences: Preferences::default(),
            diffs,
            text_menu,
            _subscriptions: subscriptions,
        }
    }

    pub fn tell(&mut self, says: CommitSays, cx: &mut Context<Self>) {
        if self.says != says {
            let files = match &says {
                CommitSays::Commit(CommitDiff::Files(files)) => files.clone(),
                _ => vec![],
            };
            self.diffs
                .update(cx, |diffs, cx| diffs.set_files(files, cx));
            self.says = says;
            cx.notify();
        }
    }

    /// Spaces are always shown here.
    pub fn set_preferences(&mut self, preferences: Preferences, cx: &mut Context<Self>) {
        if self.preferences != preferences {
            self.preferences = preferences;
            self.diffs
                .update(cx, |diffs, cx| diffs.set_wraps(preferences.wraps, cx));
            cx.notify();
        }
    }

    pub fn set_look(&mut self, look: Choices, cx: &mut Context<Self>) {
        self.diffs.update(cx, |diffs, cx| diffs.set_look(look, cx));
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        let mut preferences = self.preferences;
        preferences.arrangement = match preferences.arrangement {
            Arrangement::Unified => Arrangement::Split,
            Arrangement::Split => Arrangement::Unified,
        };
        self.set_preferences(preferences, cx);
        cx.emit(Preferred(preferences));
    }

    fn bar(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (theme, sizing) = (cx.theme(), sizing(window, cx));
        let (label, icon) = match self.preferences.arrangement {
            Arrangement::Unified => ("Switch to side-by-side diff", Icon::Columns),
            Arrangement::Split => ("Switch to unified diff", Icon::TextAlignJustify),
        };
        let named = (names::COMMIT_LAYOUT, label);
        let color = theme.colors.foreground_muted;
        let button = icon_button(named, icon, color, Place::Block, sizing, theme)
            .tooltip(Tooltip::new(label, Side::Bottom).small())
            .on_click(Box::new(cx.listener(|panel, _, _, cx| panel.arrange(cx))));
        toolbar(names::COMMIT_BAR, End::Icon, sizing, theme)
            // As in Paseo, the only button is at the very start.
            .pl_0()
            .child(button)
    }
}

impl Render for CommitPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = window.viewport_size();
        let is_compact = Viewport::new(area.width.into(), area.height.into()).is_compact();
        // A narrow window has no room for two sides.
        let arrangement = if is_compact {
            Arrangement::Unified
        } else {
            self.preferences.arrangement
        };
        self.diffs
            .update(cx, |diffs, cx| diffs.set_arrangement(arrangement, cx));
        let theme = cx.theme();
        let muted = theme.colors.foreground_muted;
        let message = match &self.says {
            CommitSays::NoFolder => Some((
                names::COMMIT_NO_FOLDER,
                "Workspace directory not found.",
                muted,
            )),
            CommitSays::Commit(CommitDiff::Unsupported) => Some((
                names::COMMIT_UNSUPPORTED,
                "Update the host to view commit diffs.",
                muted,
            )),
            CommitSays::Commit(CommitDiff::Failed) => Some((
                names::COMMIT_FAILED,
                "Failed to load diff",
                theme.colors.destructive,
            )),
            CommitSays::Commit(CommitDiff::Loading) => {
                Some((names::COMMIT_LOADING, "Loading...", muted))
            }
            CommitSays::Commit(CommitDiff::Files(files)) => {
                files
                    .is_empty()
                    .then_some((names::COMMIT_EMPTY, "No changes", muted))
            }
        };
        let size = theme.font_sizes.base;
        let body = match message {
            None => self.diffs.clone().into_any_element(),
            Some((name, text, color)) => div()
                .named(name)
                .role(Role::Label)
                .aria_label(text)
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .px_6()
                .pt(px(64.))
                .text_size(size)
                .line_height(line_height(size, window))
                .text_center()
                .text_color(color)
                .child(text)
                .into_any_element(),
        };
        div()
            .named(names::ONE_COMMIT)
            .size_full()
            .flex()
            .flex_col()
            .children((!is_compact).then(|| self.bar(window, cx)))
            .child(div().flex_1().min_h_0().w_full().child(body))
            .child(self.text_menu.clone())
    }
}
