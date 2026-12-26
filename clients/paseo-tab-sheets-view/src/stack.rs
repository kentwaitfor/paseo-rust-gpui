//! All sheets of a workspace, one over the other.

use gpui::prelude::*;
use gpui::{AnyView, Context, Entity, EventEmitter, Subscription, Window, div};
use paseo_ui::file_actions::OpenFileAction;
use paseo_ui::sheet::{TabSheet, TabSheetEvent};
use paseo_workspaces::Subject;

use crate::names;
use crate::pane::{PaneEvent, PaneHeader, SheetPane};

/// One of them.
pub struct Shown {
    pub subject: Subject,
    pub header: PaneHeader,
    /// It scrolls by itself. Only what it was when its sheet came is looked at.
    pub content: AnyView,
}

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabSheetsEvent {
    /// Its sheet is out of the window already. Leave it out of the next [`TabSheets::show`], or call
    /// [`TabSheets::stay`] if the user does not want to lose what is not saved.
    Close(Subject),
    OpenAsTab(Subject),
    /// For the file of this sheet. Where it is shown in the tree, its sheet closes by itself.
    File(Subject, OpenFileAction),
}

struct Layer {
    subject: Subject,
    pane: Entity<SheetPane>,
    sheet: Entity<TabSheet>,
    /// The user has no more to do with it, but it is still on its way out.
    is_leaving: bool,
    _heard: [Subscription; 2],
}

/// Draw it once in the window, above what the sheets come over. In a wide window it shows nothing,
/// because its owner makes tabs of them.
#[derive(Default)]
pub struct TabSheets {
    /// The last one is over the others.
    layers: Vec<Layer>,
}

impl EventEmitter<TabSheetsEvent> for TabSheets {}

impl TabSheets {
    pub fn new() -> Self {
        Self::default()
    }

    /// A new one comes over the others, and one that is not there any more goes away.
    pub fn show(&mut self, sheets: Vec<Shown>, window: &mut Window, cx: &mut Context<Self>) {
        for layer in &mut self.layers {
            let stays = sheets.iter().any(|sheet| sheet.subject == layer.subject);
            if !stays && !layer.is_leaving {
                layer.is_leaving = true;
                layer.sheet.update(cx, |sheet, cx| sheet.leave(window, cx));
            }
        }
        for shown in sheets {
            if let Some(layer) = self.layer(&shown.subject) {
                let pane = layer.pane.clone();
                pane.update(cx, |pane, cx| pane.show(shown.header, cx));
            } else {
                let layer = Self::open(shown, window, cx);
                self.layers.push(layer);
            }
        }
        cx.notify();
    }

    /// Brings one back that the user closed.
    pub fn stay(&self, subject: &Subject, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(layer) = self.layer(subject) {
            layer
                .sheet
                .update(cx, |sheet, cx| sheet.come_back(window, cx));
        }
    }

    fn layer(&self, subject: &Subject) -> Option<&Layer> {
        let mut layers = self.layers.iter();
        layers.find(|layer| layer.subject == *subject && !layer.is_leaving)
    }

    fn open(shown: Shown, window: &mut Window, cx: &mut Context<Self>) -> Layer {
        let Shown {
            subject,
            header,
            content,
        } = shown;
        let pane = cx.new(|cx| SheetPane::new(header, content, cx));
        let sheet = cx.new(|cx| TabSheet::new(names::sheet(&subject), pane.clone(), window, cx));
        let (of_pane, of_sheet) = (subject.clone(), subject.clone());
        let own = sheet.clone();
        let hear_pane = move |_: &mut Self,
                              _: &Entity<SheetPane>,
                              event: &PaneEvent,
                              window: &mut Window,
                              cx: &mut Context<Self>| {
            let subject = of_pane.clone();
            match event {
                PaneEvent::Close | PaneEvent::Back => {
                    own.update(cx, |sheet, cx| sheet.close(window, cx));
                }
                PaneEvent::OpenAsTab => cx.emit(TabSheetsEvent::OpenAsTab(subject)),
                PaneEvent::File(action) => cx.emit(TabSheetsEvent::File(subject, *action)),
            }
        };
        Layer {
            _heard: [
                cx.subscribe_in(&pane, window, hear_pane),
                cx.subscribe(
                    &sheet,
                    move |all, sheet: Entity<TabSheet>, event, cx| match event {
                        TabSheetEvent::Closed => cx.emit(TabSheetsEvent::Close(of_sheet.clone())),
                        TabSheetEvent::Left => {
                            all.layers.retain(|layer| layer.sheet != sheet);
                            cx.notify();
                        }
                    },
                ),
            ],
            subject,
            pane,
            sheet,
            is_leaving: false,
        }
    }
}

impl Render for TabSheets {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().children(self.layers.iter().map(|layer| layer.sheet.clone()))
    }
}
