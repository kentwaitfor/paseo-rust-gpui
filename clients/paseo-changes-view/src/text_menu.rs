//! What can be done with the text of the changes.

use gpui::{ClipboardItem, Context, Entity, Pixels, Point, Subscription, Window};
use paseo_ui::content::Diffs;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};

use crate::names;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAction {
    Copy,
    CopyLine,
    SelectAll,
}

pub fn menu(cx: &mut Context<Menu<TextAction>>) -> Menu<TextAction> {
    Menu::new(names::TEXT_MENU, Opens::Below, cx)
}

/// Does what is chosen.
pub fn hear<V: 'static>(
    menu: &Entity<Menu<TextAction>>,
    diffs: &Entity<Diffs>,
    cx: &mut Context<V>,
) -> Subscription {
    let diffs = diffs.clone();
    cx.subscribe(menu, move |_, _, event, cx| {
        let MenuEvent::Chosen(action) = event else {
            return;
        };
        let copied = match action {
            TextAction::Copy => diffs.read(cx).copied(),
            TextAction::CopyLine => diffs.read(cx).menu_line(),
            TextAction::SelectAll => {
                return diffs.update(cx, |diffs, cx| diffs.select_all(cx));
            }
        };
        if let Some(copied) = copied {
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
        }
    })
}

pub fn open<V>(
    menu: &Entity<Menu<TextAction>>,
    diffs: &Entity<Diffs>,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    let shown = diffs.read(cx);
    let (has_text, has_line) = (shown.copied().is_some(), shown.menu_line().is_some());
    let copy = Item::new(names::COPY, "Copy", TextAction::Copy);
    let line = Item::new(names::COPY_LINE, "Copy line", TextAction::CopyLine);
    let all = Item::new(names::SELECT_ALL, "Select all", TextAction::SelectAll);
    let entries = vec![
        copy.disabled(!has_text).into(),
        line.disabled(!has_line).into(),
        Entry::Separator,
        all.into(),
    ];
    menu.update(cx, |menu, cx| {
        menu.show(entries, cx);
        menu.open_at(at, window, cx);
    });
}
