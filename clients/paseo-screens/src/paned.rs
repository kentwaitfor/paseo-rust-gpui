//! The panes of the open workspace, each with its row of tabs and what its tab shows.

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{AnyView, App, Context, Entity, Subscription, WeakEntity, Window, div};
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::{PaneId, Panes, WorkspaceKey};
use paseo_workspaces_view::{PanesEvent, PanesView, TabsEvent, TabsView};

use crate::screens::{Clock, Screens};

/// One pane. It draws after the screens have, so it can ask them for what is in it.
struct PaneView {
    id: PaneId,
    row: Entity<TabsView>,
    screens: WeakEntity<Screens>,
}

impl Render for PaneView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Nothing is left to draw once they are gone.
        let content = self
            .screens
            .update(cx, |screens, cx| screens.draw_pane(&self.id, window, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().colors.surface0)
            .child(self.row.clone())
            .child(div().flex_1().min_h_0().children(content.ok()))
    }
}

struct Pane {
    view: Entity<PaneView>,
    row: Entity<TabsView>,
    _heard: Subscription,
}

/// Hears what the user wants of the tabs of a pane.
type HearTabs = fn(&mut Screens, &PaneId, &TabsEvent, &mut Window, &mut Context<Screens>);

/// The panes as they are drawn. `paseo-workspaces` decides which there are.
pub(crate) struct Paned {
    view: Entity<PanesView>,
    panes: BTreeMap<PaneId, Pane>,
    clock: Clock,
    hear_tabs: HearTabs,
    _heard: Subscription,
}

impl Paned {
    pub(crate) fn new(
        clock: Clock,
        hear_tabs: HearTabs,
        hear_panes: fn(&mut Screens, &PanesEvent, &mut Window, &mut Context<Screens>),
        window: &Window,
        cx: &mut Context<Screens>,
    ) -> Self {
        let view = cx.new(|_| PanesView::new());
        let _heard = cx.subscribe_in(&view, window, move |screens, _, event, window, cx| {
            hear_panes(screens, event, window, cx);
        });
        Self {
            view,
            panes: BTreeMap::new(),
            clock,
            hear_tabs,
            _heard,
        }
    }

    pub(crate) fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    /// The rows of tabs of all panes that are to see.
    pub(crate) fn rows(&self) -> impl Iterator<Item = (&PaneId, &Entity<TabsView>)> {
        self.panes.iter().map(|(id, pane)| (id, &pane.row))
    }

    /// Shows all panes of a workspace, or in a compact window the one with the focus. A row stays as
    /// the user scrolled it for as long as its pane is to see.
    pub(crate) fn show(
        &mut self,
        workspace: &WorkspaceKey,
        panes: &Panes,
        is_compact: bool,
        window: &mut Window,
        cx: &mut Context<Screens>,
    ) {
        let ids = match is_compact {
            true => vec![panes.focused()],
            false => panes.open(),
        };
        self.panes.retain(|pane, _| ids.contains(&pane));
        for id in ids {
            if !self.panes.contains_key(id) {
                let pane = self.make(id, window, cx);
                self.panes.insert(id.clone(), pane);
            }
        }
        let contents = self.panes.iter();
        let contents = contents.map(|(id, pane)| (id.clone(), pane.view.clone().into()));
        let contents = contents.collect();
        self.view.update(cx, |view, cx| {
            view.show(workspace, panes, is_compact, contents, window, cx);
        });
    }

    fn make(&self, id: &PaneId, window: &Window, cx: &mut Context<Screens>) -> Pane {
        let clock = self.clock.clone();
        let row = cx.new(|cx| {
            let mut row = TabsView::new(move |cx: &App| clock(cx), cx);
            row.in_pane(id.clone(), &self.view, cx);
            row
        });
        let (own, hear) = (id.clone(), self.hear_tabs);
        let _heard = cx.subscribe_in(&row, window, move |screens, _, event, window, cx| {
            hear(screens, &own, event, window, cx);
        });
        let screens = cx.weak_entity();
        let view = cx.new(|_| PaneView {
            id: id.clone(),
            row: row.clone(),
            screens,
        });
        Pane { view, row, _heard }
    }
}
