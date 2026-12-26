//! On a phone there is no room for a tree beside the changes, so a button opens one.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Pixels, Subscription, Window, div, px};
use paseo_content::diff::File;
use paseo_ui::button::{FLOATING, floating_button};
use paseo_ui::file_menu::{FileAction, Offers};
use paseo_ui::icon::Icon;
use paseo_ui::names::Name;
use paseo_ui::sheet::Cover;
use paseo_ui::theme::ActiveTheme;

use crate::files::{Files, FilesEvent};
use crate::names;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JumpEvent {
    To(String),
    Wanted(FileAction, String),
}

const GAP: Pixels = px(12.);
/// What the changes leave free below their end.
pub const ROOM: Pixels = px(60.);
const TITLE: &str = "Jump to file";

pub struct Jump {
    files: Entity<Files>,
    sheet: Entity<Cover>,
    _files: Subscription,
}

impl EventEmitter<JumpEvent> for Jump {}

/// The tree with the space around it.
struct Inside(Entity<Files>);

impl Render for Inside {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Its icons are below that of the title, and its numbers below the button that closes it.
        let files = div().size_full().pl(px(12.)).pr_4().pt_2();
        files.child(self.0.clone())
    }
}

impl Jump {
    pub fn new(offers: Offers, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|cx| Files::new(offers, cx));
        let inside = cx.new(|_| Inside(files.clone()));
        let scroll = files.read(cx).scroll();
        let title = (Icon::FolderTree, TITLE);
        let sheet = cx.new(|cx| Cover::new(names::JUMP_SHEET, title, inside, scroll, cx));
        Self {
            _files: cx.subscribe_in(&files, window, |own, _, event, window, cx| match event {
                FilesEvent::Chosen(path) => {
                    own.sheet.update(cx, |sheet, cx| sheet.close(window, cx));
                    cx.emit(JumpEvent::To(path.clone()));
                }
                FilesEvent::Wanted(action, path) => {
                    cx.emit(JumpEvent::Wanted(*action, path.clone()));
                }
                // Nobody keeps that. All folders are open the next time.
                FilesEvent::Folded => {}
            }),
            files,
            sheet,
        }
    }

    pub fn set_offers(&mut self, offers: &Offers, cx: &mut Context<Self>) {
        self.files
            .update(cx, |tree, _| tree.set_offers(offers.clone()));
    }

    pub fn set_files(&mut self, files: Vec<Arc<File>>, cx: &mut Context<Self>) {
        self.files.update(cx, |tree, cx| tree.set_files(files, cx));
    }
}

impl Render for Jump {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let below = window.insets().safe_area.bottom;
        let named: (Name, &str) = (names::JUMP, TITLE);
        let open = cx.listener(|own, _, window, cx| {
            own.files
                .update(cx, |files, cx| files.set_closed(HashSet::new(), cx));
            own.sheet.update(cx, |sheet, cx| sheet.open(window, cx));
        });
        let button = floating_button(named, Icon::FolderTree, cx.theme()).on_click(Box::new(open));
        div()
            .absolute()
            .right(px(16.))
            .bottom(GAP + below)
            .size(FLOATING)
            .child(button)
            .child(self.sheet.clone())
    }
}
