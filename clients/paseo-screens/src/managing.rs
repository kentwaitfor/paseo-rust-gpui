//! Changing and deleting the labels of a daemon.

use gpui::prelude::*;
use gpui::{Context, Entity, Window};
use paseo_client::Failure;
use paseo_ui::question::{self, Question};
use paseo_workspaces::{End, LabelChange, LabelName, question_before_deleting};
use paseo_workspaces_view::{ManageLabels, ManageLabelsEvent, names};

use crate::labels::reason;
use crate::screens::Screens;

/// The sheet, once it was open. It stays for what is still being saved when it closes.
#[derive(Default)]
pub(crate) struct Open(Option<Entity<ManageLabels>>);

impl Screens {
    pub(crate) fn manage_labels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = self.managing.0.clone().unwrap_or_else(|| {
            let sheet = cx.new(|cx| ManageLabels::new(window, cx));
            cx.subscribe_in(&sheet, window, Self::hear_managing)
                .detach();
            self.managing.0 = Some(sheet.clone());
            sheet
        });
        self.follow_managing(cx);
        // Without the shell nobody can manage anything.
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::MANAGER, sheet, window, cx);
        });
    }

    /// Tells the sheet which labels there are now.
    pub(crate) fn follow_managing(&self, cx: &mut Context<Self>) {
        if let Some(sheet) = &self.managing.0 {
            let catalog = self.catalog();
            sheet.update(cx, |sheet, cx| sheet.follow(catalog, cx));
        }
    }

    fn hear_managing(
        &mut self,
        sheet: &Entity<ManageLabels>,
        event: &ManageLabelsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ManageLabelsEvent::Save(change) => self.save_label(sheet, change, window, cx),
            ManageLabelsEvent::Delete(label) => self.delete_label(sheet, label, window, cx),
        }
    }

    fn save_label(
        &self,
        sheet: &Entity<ManageLabels>,
        change: &LabelChange,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some(daemon) = self.daemon_here() else {
            return;
        };
        let (done, sheet) = (daemon.update_label(change), sheet.downgrade());
        cx.spawn_in(window, async move |_, cx| {
            let end = done.await.map_or_else(failed, |()| End::Done);
            let _ = sheet.update_in(cx, |sheet, window, cx| sheet.settle(end, window, cx));
        })
        .detach();
    }

    /// The user is asked once the daemon said how many workspaces have the label.
    fn delete_label(
        &self,
        sheet: &Entity<ManageLabels>,
        label: &LabelName,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some(daemon) = self.daemon_here().cloned() else {
            return;
        };
        let (sheet, label) = (sheet.downgrade(), label.clone());
        let counted = daemon.count_labelled(&label);
        cx.spawn_in(window, async move |_, cx| {
            let end = match counted.await {
                Err(why) => failed(why),
                Ok(workspaces) => {
                    let (title, text) = question_before_deleting(&label, workspaces);
                    let question = Question::new(title, text, "Delete");
                    let asked = cx.update(|window, cx| question::ask(question, window, cx));
                    let Ok(asked) = asked else {
                        // The window is gone.
                        return;
                    };
                    match asked.await {
                        true => {
                            let done = daemon.delete_label(&label).await;
                            done.map_or_else(failed, |()| End::Done)
                        }
                        false => End::Refused,
                    }
                }
            };
            let _ = sheet.update_in(cx, |sheet, window, cx| sheet.settle(end, window, cx));
        })
        .detach();
    }
}

#[expect(clippy::needless_pass_by_value, reason = "it ends a chain")]
fn failed(why: Failure) -> End {
    End::Failed(reason(&why))
}
