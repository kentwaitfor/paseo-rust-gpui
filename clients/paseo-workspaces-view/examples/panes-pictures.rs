//! Saves pictures of panes and of tabs that somebody drags between them, with the names of those that
//! `panes-pictures.ts` takes of Paseo. No window opens.
//!
//!   cargo run -p paseo-workspaces-view --example panes-pictures -- <folder>

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyView, App, Context, Entity, Pixels, Point, Window, div, point, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::font;
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};
use paseo_workspaces::{HostId, Side, Subject, Tab, Tabs, WorkspaceKey};
use paseo_workspaces_view::{Extent, PanesView, TabsView};

struct Pane(Entity<TabsView>);

impl Render for Pane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().flex_col().child(self.0.clone())
    }
}

struct Page(Entity<PanesView>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().size_full().font_family(font::interface(cx));
        page.bg(cx.theme().colors.surface0).child(self.0.clone())
    }
}

/// Two terminals and, in a pane on this side of them, a page for something new.
fn tabs(side: Option<Side>) -> Tabs {
    let workspace = WorkspaceKey {
        host: HostId("host".into()),
        id: "here".into(),
    };
    let mut tabs = Tabs::new(workspace);
    let [one, two] = ["one", "two"].map(|id| Subject::Terminal(id.into()));
    tabs.go_to(one.clone());
    tabs.go_to(two);
    tabs.select(&one);
    if let Some(side) = side {
        let pane = tabs.paned().panes().focused().clone();
        tabs.split(&pane, side);
    }
    tabs
}

fn page(side: Option<Side>, extent: Extent, window: &mut Window, cx: &mut Context<Page>) -> Page {
    let tabs = tabs(side);
    let paned = tabs.paned();
    let view = cx.new(|_| PanesView::new());
    let clock = |_: &App| Timestamp::UNIX_EPOCH.to_zoned(TimeZone::UTC);
    let contents = paned.panes().open().into_iter().map(|id| {
        let shown = paned.row(id).iter().map(|subject| Tab {
            subject: subject.clone(),
            title: Some(match subject {
                Subject::New(_) => "New tab".into(),
                _ => "cat".into(),
            }),
            state: None,
            provider: None,
            is_selected: paned.selected_in(id) == Some(subject),
            is_unsaved: false,
            setup: None,
            last_activity: None,
            address: None,
        });
        let shown = shown.collect();
        let row = cx.new(|cx| {
            let mut row = TabsView::new(clock, cx);
            row.in_pane(id.clone(), &view, cx);
            row.show(shown, cx);
            row
        });
        (id.clone(), AnyView::from(cx.new(|_| Pane(row))))
    });
    let contents: BTreeMap<_, _> = contents.collect();
    view.update(cx, |view, cx| {
        view.show(
            tabs.workspace(),
            paned.panes(),
            extent,
            contents,
            window,
            cx,
        );
    });
    Page(view)
}

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    let at = |x: f32, y: f32| point(px(x), px(y));
    // Where Paseo has the first tab, the one of the second pane, and the buttons.
    let first: Point<Pixels> = at(38., 17.5);
    let maximize = at(403.5, 17.5);
    let right = Some(Side::Right);
    let looks = [
        ("one", None, None),
        ("menu", None, Some(Step::Click(at(864.5, 17.5), 1))),
        ("beside", right, None),
        ("below", Some(Side::Below), None),
        ("hovered", right, Some(Step::MoveTo(maximize))),
        ("maximized", right, Some(Step::Click(maximize, 1))),
        ("drag-right", right, Some(Step::Hold(first, at(836., 382.)))),
        (
            "drag-middle",
            right,
            Some(Step::Hold(first, at(660., 420.))),
        ),
        ("drag-row", right, Some(Step::Hold(first, at(531., 17.5)))),
        ("focus", None, None),
    ];
    let wait = Step::Wait(Duration::from_secs(1));
    for (name, side, act) in looks {
        let (extent, room) = match name {
            // It has the whole window.
            "focus" => (Extent::Focused, size(px(1200.), px(800.))),
            _ => (Extent::All, size(px(880.), px(764.))),
        };
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let mut steps = vec![Step::MoveTo(at(280., 664.)), wait];
            steps.extend(act);
            steps.push(wait);
            picture_after(
                &steps,
                &folder.join(format!("{name}-{theme:?}.png").to_lowercase()),
                room,
                Preference::Always(theme),
                |window, cx| {
                    font::choose(&["Liberation Sans".into()], &["Liberation Mono".into()], cx);
                    page(side, extent, window, cx)
                },
            );
        }
    }
}
