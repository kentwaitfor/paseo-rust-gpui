//! Draws menus into a folder, light and dark, without opening a window. In a narrow one the menu is
//! a sheet.
//!
//!   cargo run -p paseo-ui --features driver --example menus -- <folder>

use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, Pixels, Window, div, point, px, size};
use paseo_ui::driver::picture;
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Entry, Item, Menu, Opens};
use paseo_ui::names::Name;
use paseo_ui::shortcut::Shortcut;
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName, icon};

struct Page {
    menu: Entity<Menu<&'static str>>,
    /// Where the button is in the original's window of this size.
    button: Bounds<Pixels>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = div()
            .absolute()
            .left(self.button.left())
            .top(self.button.top())
            .w(self.button.size.width)
            .h(self.button.size.height)
            .child(self.menu.clone());
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .when(cfg!(target_os = "linux"), |page| {
                page.font_family("Liberation Sans")
            })
            .child(button)
    }
}

type Entries = Vec<Entry<&'static str>>;

/// The menu of a workspace.
fn header() -> Entries {
    let item = |label, icon| Item::new(Name::new(label), label, label).icon(icon).into();
    let archived = Item::submenu(Name::new("archived"), "Archived agents", vec![]);
    vec![
        item("Copy workspace path", Icon::Copy),
        item("Copy branch name", Icon::Copy),
        item("Import session", Icon::Import),
        archived.icon(Icon::ArchiveRestore).into(),
    ]
}

/// The same on a phone, where it also has what the tabs have elsewhere.
fn header_on_phone() -> Entries {
    let item = |label| Item::new(Name::new(label), label, label);
    let mut entries = header();
    let reopen = item("Reopen closed tab").icon(Icon::RotateCcw);
    let reopen = reopen.shortcut(Shortcut::same("Shift+T")).disabled(true);
    entries.insert(3, reopen.into());
    let archive = item("Archive workspace").icon(Icon::Archive);
    entries.extend([Entry::Separator, archive.into(), Entry::Separator]);
    entries.push(Entry::Label("Terminal profiles".into()));
    let profiles = ["Claude Code", "Codex", "OpenCode", "Pi"];
    entries.extend(profiles.map(|label| item(label).icon(Icon::Terminal).into()));
    entries.extend([Entry::Separator, item("Edit profiles").into()]);
    entries
}

/// How the sidebar shows its list.
fn display() -> Entries {
    let submenu = |label, entries| Item::submenu(Name::new(label), label, entries);
    let grouping = ["Project", "Status", "None"].map(|label| {
        let item = Item::new(Name::of("grouping", label), label, label);
        let item = item.icon_of(Icon::FolderPlus, icon::SM);
        item.chosen(label == "Project").into()
    });
    let background = Item::new(Name::new("background"), "Show background", "background");
    vec![
        submenu("Grouping", grouping.into()).value("Project").into(),
        submenu("Sort", vec![]).value("Created").into(),
        submenu("Title", vec![]).value("Title").into(),
        submenu("Show", vec![]).into(),
        Entry::Separator,
        background.stays_open().chosen(false).into(),
    ]
}

fn page(
    entries: Entries,
    button: [f32; 4],
    (opens, width): (Opens, f32),
    keys: &'static str,
    window: &mut Window,
    cx: &mut Context<Page>,
) -> Page {
    let menu = cx.new(|cx| {
        let menu = Menu::new(Name::new("menu"), opens, cx);
        menu.width(px(width))
            .sheet_on_phones(Some("Workspace actions".into()))
    });
    menu.update(cx, |menu, cx| menu.show(entries, cx));
    let opened = menu.clone();
    cx.spawn_in(window, async move |_, cx| {
        let _ = opened.update_in(cx, |menu, window, cx| menu.open(window, cx));
        // The menu has to be in a picture before a key can reach it.
        let picture = std::time::Duration::from_millis(50);
        cx.background_executor().timer(picture).await;
        let _ = cx.update(|window, cx| {
            for key in keys.split_whitespace() {
                window.dispatch_keystroke(gpui::Keystroke::parse(key).expect("a key"), cx);
            }
        });
    })
    .detach();
    let [x, y, width, height] = button.map(px);
    let button = Bounds::new(point(x, y), size(width, height));
    Page { menu, button }
}

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    for theme in [ThemeName::Light, ThemeName::Dark] {
        let file = |name: &str| folder.join(format!("{name}-{theme:?}-port.png").to_lowercase());
        let preference = Preference::Always(theme);
        let (wide, narrow) = (size(px(1200.), px(800.)), size(px(390.), px(844.)));
        let header_button = [406.375, 4.5, 26., 26.];
        picture(&file("header"), wide, preference, |window, cx| {
            page(
                header(),
                header_button,
                (Opens::Below, 220.),
                "",
                window,
                cx,
            )
        });
        picture(&file("display"), wide, preference, |window, cx| {
            let button = [283., 48., 28., 28.];
            page(
                display(),
                button,
                (Opens::BelowAtEnd, 232.),
                "enter",
                window,
                cx,
            )
        });
        picture(&file("sheet"), narrow, preference, |window, cx| {
            page(
                header_on_phone(),
                header_button,
                (Opens::Below, 220.),
                "",
                window,
                cx,
            )
        });
    }
}
