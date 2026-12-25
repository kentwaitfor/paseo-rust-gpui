//! The list of tasks that opens from its button.

use std::rc::Rc;

use gpui::prelude::*;
use paseo_client::chat::{Task, TaskStatus};
use paseo_ui::menu::{self, Entry};
use paseo_ui::names::Name;
use paseo_ui::task::{Stage, task};

use super::TrackEvent;
use crate::names;

/// How many are done, or `None` without tasks.
pub(super) fn summary(tasks: &[Task]) -> Option<String> {
    let is_done = |task: &&Task| task.status() == TaskStatus::Completed;
    let done = tasks.iter().filter(is_done).count();
    (!tasks.is_empty()).then(|| format!("{done}/{} tasks", tasks.len()))
}

pub(super) fn entries(tasks: &[Task]) -> Vec<Entry<TrackEvent>> {
    let rows = tasks.iter().enumerate().map(|(at, own)| {
        let label = own.label().to_owned();
        let stage = match own.status() {
            TaskStatus::Pending => Stage::Waiting,
            TaskStatus::InProgress => Stage::Running,
            TaskStatus::Completed => Stage::Done,
        };
        let text = label.clone();
        let draw: menu::Draw = Rc::new(move |_, window, cx| {
            vec![
                task(&text, stage, window, cx)
                    .flex_auto()
                    .into_any_element(),
            ]
        });
        let name = Name::of(names::TASK, at);
        Entry::Row(menu::Row::to_read(name, label, draw))
    });
    rows.collect()
}
