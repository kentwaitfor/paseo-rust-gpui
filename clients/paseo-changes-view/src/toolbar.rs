//! The bar over the changes.

use gpui::prelude::*;
use gpui::{Context, Div, SharedString, Stateful, Window, px};
use paseo_changes::Comparison;
use paseo_content::diff::Arrangement;
use paseo_ui::color::Color;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::spinner_of;
use paseo_ui::menu::{Entry, Item, Menu, Opens};
use paseo_ui::names::Name;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::theme::icon::SM;
use paseo_ui::toolbar::{End, controls, label_button, lead, toolbar, toolbar_button};

use crate::counts::counts;
use crate::names;
use crate::panel::{Preferences, Shows};

/// What the bar can do besides choosing a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    OpenTab,
    CollapseAll,
    ExpandAll,
    Arrangement,
    Spaces,
    Wrap,
    Inline,
}

/// What the bar says.
pub struct Bar {
    pub comparison: Comparison,
    /// None while nobody knows.
    pub counts: Option<(u64, u64)>,
    pub shows: Shows,
    pub preferences: Preferences,
    pub is_compact: bool,
    pub has_files: bool,
    pub all_are_closed: bool,
    pub shows_tree: bool,
    /// None if the daemon can't.
    pub refreshes: Option<bool>,
}

const fn comparison_label(comparison: Comparison) -> &'static str {
    match comparison {
        Comparison::All => "All changes",
        Comparison::Uncommitted => "Uncommitted",
        Comparison::Base => "Committed",
    }
}

pub fn comparisons(chosen: Comparison, committed: Option<SharedString>) -> Vec<Entry<Comparison>> {
    let item = |name, comparison| {
        Item::new(name, comparison_label(comparison), comparison).chosen(chosen == comparison)
    };
    let base = item(names::MODE_COMMITTED, Comparison::Base);
    let base = match committed {
        Some(text) => base.description(text),
        None => base,
    };
    vec![
        item(names::MODE_ALL, Comparison::All).into(),
        Entry::Separator,
        item(names::MODE_UNCOMMITTED, Comparison::Uncommitted).into(),
        Entry::Separator,
        base.into(),
    ]
}

pub fn comparison_menu(cx: &mut Context<Menu<Comparison>>) -> Menu<Comparison> {
    Menu::new(names::MODE_MENU, Opens::Below, cx).width(px(260.))
}

pub fn option_menu(cx: &mut Context<Menu<Choice>>) -> Menu<Choice> {
    Menu::new(names::OPTIONS_MENU, Opens::BelowAtEnd, cx).width(px(240.))
}

/// One of the options, as an item of the menu or as a button.
struct Offered {
    choice: Choice,
    name: Name,
    label: &'static str,
    /// What it is called in the menu, if that is something else.
    in_menu: Option<&'static str>,
    icon: Icon,
    is_on: Option<bool>,
}

impl Bar {
    fn offered(&self) -> Vec<Offered> {
        let mut offered = vec![];
        if self.has_files {
            let (choice, label, icon) = if self.all_are_closed {
                (
                    Choice::ExpandAll,
                    "Expand all files",
                    Icon::ListChevronsUpDown,
                )
            } else {
                (
                    Choice::CollapseAll,
                    "Collapse all files",
                    Icon::ListChevronsDownUp,
                )
            };
            offered.push(Offered {
                choice,
                name: names::COLLAPSE_ALL,
                label,
                in_menu: None,
                icon,
                is_on: None,
            });
        }
        let preferences = &self.preferences;
        if !self.is_compact {
            let is_split = preferences.arrangement == Arrangement::Split;
            offered.push(Offered {
                choice: Choice::Arrangement,
                name: names::LAYOUT,
                label: if is_split {
                    "Switch to unified diff"
                } else {
                    "Switch to side-by-side diff"
                },
                in_menu: Some("Side-by-side diff"),
                icon: Icon::Columns,
                is_on: Some(is_split),
            });
        }
        offered.push(Offered {
            choice: Choice::Spaces,
            name: names::SPACES,
            label: if preferences.ignores_spaces {
                "Show whitespace"
            } else {
                "Hide whitespace"
            },
            in_menu: None,
            icon: Icon::Pilcrow,
            is_on: Some(preferences.ignores_spaces),
        });
        offered.push(Offered {
            choice: Choice::Wrap,
            name: names::WRAP,
            label: if preferences.wraps {
                "Scroll long lines"
            } else {
                "Wrap long lines"
            },
            in_menu: None,
            icon: Icon::TextWrap,
            is_on: Some(preferences.wraps),
        });
        offered
    }

    pub fn options(&self) -> Vec<Entry<Choice>> {
        let mut entries = vec![];
        if self.shows == Shows::Tree {
            let item = Item::new(names::OPEN_TAB, "Open Diff tab", Choice::OpenTab);
            entries.push(item.icon_of(Icon::Maximize, SM).into());
        } else {
            for offered in self.offered() {
                let label = offered.in_menu.unwrap_or(offered.label);
                let item = Item::new(offered.name, label, offered.choice);
                let item = item.icon_of(offered.icon, SM);
                let Some(is_on) = offered.is_on else {
                    entries.extend([item.into(), Entry::Separator]);
                    continue;
                };
                entries.push(item.chosen(is_on).into());
            }
        }
        if !self.is_compact {
            let item = Item::new(names::INLINE, "Inline diff", Choice::Inline);
            let item = item.chosen(self.preferences.is_inline);
            entries.extend([Entry::Separator, item.into()]);
        }
        entries
    }
}

/// The menus of the bar, and what its buttons do.
pub struct Parts<V> {
    pub comparisons: gpui::Entity<Menu<Comparison>>,
    pub options: gpui::Entity<Menu<Choice>>,
    pub choose: fn(&mut V, Choice, &mut Context<V>),
    pub toggle_tree: fn(&mut V, &mut Context<V>),
    pub refresh: fn(&mut V, &mut Context<V>),
}

impl Bar {
    pub fn draw<V: 'static>(
        self,
        parts: &Parts<V>,
        sizing: Sizing,
        window: &Window,
        cx: &Context<V>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let bar = toolbar(names::TOOLBAR, End::Icon, sizing, theme)
            .when(self.shows == Shows::Tree, |bar| {
                bar.bg(theme.colors.surface_sidebar)
            });
        let mut start = lead();
        let mut end = controls();
        if self.shows != Shows::Changes {
            let menu = parts.comparisons.clone();
            let is_open = menu.read(cx).is_open();
            let label = comparison_label(self.comparison);
            let named = (names::MODE, "Diff mode");
            let toggled = menu.clone();
            let button = label_button(named, label, is_open, sizing, window, theme)
                .on_click(Box::new(move |_, window, cx| {
                    toggled.update(cx, |menu, cx| menu.toggle(window, cx));
                }))
                .child(menu);
            start = start.child(button).children(
                self.counts
                    .map(|sums| counts(names::COUNTS, sums, window, theme)),
            );
        }
        if self.shows == Shows::Both && !self.is_compact && self.has_files {
            let label = if self.shows_tree {
                "Hide folder tree"
            } else {
                "Show folder tree"
            };
            let toggle = parts.toggle_tree;
            let button =
                toolbar_button((names::TOGGLE_TREE, label), Icon::FolderTree, sizing, theme)
                    .highlighted(self.shows_tree, theme)
                    .on_click(Box::new(
                        cx.listener(move |view, _, _, cx| toggle(view, cx)),
                    ));
            end = end.child(button);
        }
        if let Some(is_refreshing) = self.refreshes {
            end = if is_refreshing {
                end.child(refreshing(sizing, theme.colors.foreground_extra_muted))
            } else {
                let refresh = parts.refresh;
                let named = (names::REFRESH, "Refresh");
                let button = toolbar_button(named, Icon::RotateCw, sizing, theme).on_click(
                    Box::new(cx.listener(move |view, _, _, cx| refresh(view, cx))),
                );
                end.child(button)
            };
        }
        if self.shows == Shows::Changes {
            for offered in self.offered() {
                let (choose, choice) = (parts.choose, offered.choice);
                let named = (offered.name, offered.label);
                let button = toolbar_button(named, offered.icon, sizing, theme)
                    .highlighted(offered.is_on == Some(true), theme)
                    .on_click(Box::new(
                        cx.listener(move |view, _, _, cx| choose(view, choice, cx)),
                    ));
                end = end.child(button);
            }
        } else {
            let menu = parts.options.clone();
            let is_open = menu.read(cx).is_open();
            let toggled = menu.clone();
            let named = (names::OPTIONS, "Diff options");
            let button = toolbar_button(named, Icon::Ellipsis, sizing, theme)
                .highlighted(is_open, theme)
                .on_click(Box::new(move |_, window, cx| {
                    toggled.update(cx, |menu, cx| menu.toggle(window, cx));
                }))
                .child(menu);
            end = end.child(button);
        }
        bar.child(start).child(end)
    }
}

/// In place of the button, which does nothing meanwhile.
fn refreshing(sizing: Sizing, color: Color) -> Div {
    use paseo_ui::button::Place;
    gpui::div()
        .size(Place::Block.size(sizing))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .opacity(0.5)
        .child(spinner_of(
            names::REFRESH,
            Place::Block.glyph(sizing),
            color,
        ))
}
