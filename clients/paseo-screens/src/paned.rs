//! The panes of the open workspace, each with its row of tabs and what its tab shows.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, AnyView, App, ClickEvent, Context, Entity, Subscription, Window, div};
use jiff::Zoned;
use paseo_ui::control::Press;
use paseo_ui::names::Name;
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::{Node, PaneId, Panes, Tab};
use paseo_workspaces_view::{PanesEvent, PanesView, TabsEvent, TabsView};

use crate::screens::Screens;
use crate::waiting;

type Retry = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What is below the row of tabs.
pub(crate) enum Body {
    Nothing,
    View(AnyView),
    Loading(Name, &'static str),
    NoFolder,
    /// Why a chat did not load, and what tries it again.
    Failed(String, Retry),
}

/// What a pane shows now.
pub(crate) struct Content {
    pub tabs: Vec<Tab>,
    pub body: Body,
}

/// One pane.
struct PaneView {
    row: Entity<TabsView>,
    body: Body,
}

impl PaneView {
    fn draw_body(&self, window: &Window, cx: &App) -> AnyElement {
        match &self.body {
            Body::Nothing => div().into_any_element(),
            Body::View(view) => view.clone().into_any_element(),
            Body::Loading(name, label) => {
                waiting::loading(name.clone(), label, cx).into_any_element()
            }
            Body::NoFolder => waiting::no_folder(window, cx).into_any_element(),
            Body::Failed(why, retry) => {
                let retry = Rc::clone(retry);
                let retry: Press = Box::new(move |event, window, cx| retry(event, window, cx));
                waiting::failed(why.clone(), retry, window, cx).into_any_element()
            }
        }
    }
}

impl Render for PaneView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().colors.surface0)
            .child(self.row.clone())
            .child(div().flex_1().min_h_0().child(self.draw_body(window, cx)))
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
    clock: Rc<dyn Fn(&App) -> Zoned>,
    hear_tabs: HearTabs,
    _heard: Subscription,
}

impl Paned {
    pub fn new(
        clock: Rc<dyn Fn(&App) -> Zoned>,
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

    pub fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    /// The rows of tabs of all panes.
    pub fn rows(&self) -> impl Iterator<Item = &Entity<TabsView>> {
        self.panes.values().map(|pane| &pane.row)
    }

    /// Shows all panes, or in a compact window the one with the focus. A row stays as the user
    /// scrolled it for as long as its pane is to see.
    pub fn show(
        &mut self,
        panes: &Panes,
        is_compact: bool,
        folder: Option<&str>,
        content: impl Fn(&PaneId) -> Content,
        window: &mut Window,
        cx: &mut Context<Screens>,
    ) {
        let focused = panes.focused().clone();
        let root = match is_compact {
            true => Node::Pane(focused.clone()),
            false => panes.canvas(),
        };
        let ids: Vec<_> = root.panes().into_iter().cloned().collect();
        self.panes.retain(|pane, _| ids.contains(pane));
        let mut contents = BTreeMap::new();
        for id in ids {
            let Content { tabs, body } = content(&id);
            if !self.panes.contains_key(&id) {
                let pane = self.make(&id, window, cx);
                self.panes.insert(id.clone(), pane);
            }
            let pane = &self.panes[&id];
            pane.row.update(cx, |row, cx| {
                row.set_folder(folder.map(Into::into));
                row.show(tabs, cx);
            });
            pane.view.update(cx, |view, cx| {
                view.body = body;
                cx.notify();
            });
            contents.insert(id, pane.view.clone().into());
        }
        self.view.update(cx, |view, cx| {
            view.show(root, focused, contents, window, cx);
        });
    }

    fn make(&self, id: &PaneId, window: &Window, cx: &mut Context<Screens>) -> Pane {
        let clock = Rc::clone(&self.clock);
        let row = cx.new(|cx| TabsView::new(move |cx| clock(cx), cx));
        let (own, hear) = (id.clone(), self.hear_tabs);
        let _heard = cx.subscribe_in(&row, window, move |screens, _, event, window, cx| {
            hear(screens, &own, event, window, cx);
        });
        let view = cx.new(|_| PaneView {
            row: row.clone(),
            body: Body::Nothing,
        });
        Pane { view, row, _heard }
    }
}
