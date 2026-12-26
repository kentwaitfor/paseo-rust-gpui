//! Saves pictures of a file and a subagent in their sheets, with the names of those that
//! `tab-sheet-pictures.ts` takes of Paseo. What is below their headers is left out. No window opens.
//!
//!   cargo run -p paseo-tab-sheets-view --example tab-sheet-pictures -- <folder>

use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyView, Context, Empty, Window, div, point, px, size};
use paseo_tab_sheets_view::{Mark, PaneHeader, SheetPane, Shown, TabSheets};
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::file_actions::OpenFileOffers;
use paseo_ui::font;
use paseo_ui::icon::Icon;
use paseo_ui::sheet::TabSheet;
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};
use paseo_workspaces::Subject;
use paseo_workspaces_view::names::tab;

struct Page(AnyView);

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().size_full().bg(cx.theme().colors.surface0);
        page.font_family(font::interface(cx)).child(self.0.clone())
    }
}

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    let wait = Step::Wait(Duration::from_secs(1));
    let file = PaneHeader {
        mark: Mark::File("linked.ts".into()),
        title: "linked.ts".into(),
        may_be_tab: false,
        file: Some(OpenFileOffers {
            shows_in_tree: true,
            downloads: true,
            has_relative_path: true,
            ..OpenFileOffers::default()
        }),
    };
    let subagent = PaneHeader {
        mark: Mark::Icon(Icon::Bot),
        title: "A subagent with a title that is too long for the header".into(),
        may_be_tab: true,
        file: None,
    };
    let open_menu = Step::Click(point(px(304.), px(123.)), 1);
    let looks = [
        ("file", &file, wait),
        ("menu", &file, open_menu),
        ("subagent", &subagent, wait),
    ];
    for (name, header, step) in looks {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let header = header.clone();
            picture_after(
                &[wait, step, wait],
                &folder.join(format!("{name}-{theme:?}.png").to_lowercase()),
                size(px(390.), px(844.)),
                Preference::Always(theme),
                |window, cx| {
                    font::choose(&["Liberation Sans".into()], &["Liberation Mono".into()], cx);
                    let (subject, empty) = (Subject::File(name.into()), cx.new(|_| Empty));
                    if header.may_be_tab {
                        // As the list of subagents shows it.
                        let pane = cx.new(|cx| SheetPane::new(header, empty, cx).with_back());
                        let sheet = cx.new(|cx| TabSheet::new(tab(&subject), pane, window, cx));
                        return Page(sheet.into());
                    }
                    let sheets = cx.new(|_| TabSheets::new());
                    let shown = Shown {
                        subject,
                        header,
                        content: empty.into(),
                    };
                    sheets.update(cx, |sheets, cx| sheets.show(vec![shown], window, cx));
                    Page(sheets.into())
                },
            );
        }
    }
}
