//! What a right click on the text of changes offers.

use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Entity, Pixels, Point, Subscription, Window};
use paseo_ui::content::Diffs;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};

use crate::names;

/// What can be done with the text of the changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextAction {
    Copy,
    CopyLine,
    SelectAll,
}

/// It is only to see while it is open.
pub struct TextMenu {
    diffs: Entity<Diffs>,
    menu: Entity<Menu<TextAction>>,
    _chosen: Subscription,
}

impl TextMenu {
    pub fn new(diffs: Entity<Diffs>, cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| Menu::new(names::TEXT_MENU, Opens::Below, cx));
        Self {
            diffs,
            _chosen: cx.subscribe(&menu, |own, _, event, cx| {
                if let MenuEvent::Chosen(action) = event {
                    own.act(*action, cx);
                }
            }),
            menu,
        }
    }

    pub fn open(&self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.diffs.read(cx);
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
        self.menu.update(cx, |menu, cx| {
            menu.show(entries, cx);
            menu.open_at(at, window, cx);
        });
    }

    fn act(&self, action: TextAction, cx: &mut Context<Self>) {
        let diffs = self.diffs.read(cx);
        let copied = match action {
            TextAction::Copy => diffs.copied(),
            TextAction::CopyLine => diffs.menu_line(),
            TextAction::SelectAll => {
                return self.diffs.update(cx, |diffs, cx| diffs.select_all(cx));
            }
        };
        if let Some(copied) = copied {
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
        }
    }
}

impl Render for TextMenu {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.menu.clone()
    }
}
