//! Task lists. Each change of a list makes rows that say what is new.

use std::sync::Arc;

use paseo_protocol::{
    AgentTimelineItemPayloadTodoItemsItem, AgentTimelineItemPayloadTodoItemsItemStatus as Status,
};
use serde_json::Value;

use super::reduce::{Lane, Step, new_id};
use super::row::{Content, Row, Task, TaskList, TaskNews, TaskStatus};
use super::text::{is_space, trim};

pub(super) fn task_of(item: &AgentTimelineItemPayloadTodoItemsItem) -> Task {
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    Task {
        text: item.text.clone(),
        completed: item.completed,
        id: filled(&item.id),
        status: item.status.map(|status| match status {
            Status::Pending => TaskStatus::Pending,
            Status::InProgress => TaskStatus::InProgress,
            Status::Completed => TaskStatus::Completed,
        }),
        active_form: filled(&item.active_form),
    }
}

impl Task {
    #[must_use]
    pub fn status(&self) -> TaskStatus {
        match self.status {
            _ if self.completed => TaskStatus::Completed,
            Some(status) => status,
            None => TaskStatus::Pending,
        }
    }

    /// What to call it now. Some agents have another text for as long as they work on it.
    #[must_use]
    pub fn label(&self) -> &str {
        let doing = self.active_form.as_deref().filter(|text| !text.is_empty());
        let doing = doing.filter(|_| self.status() == TaskStatus::InProgress);
        doing.unwrap_or(&self.text)
    }

    /// What tells it from the others: its ID, or else its place and text.
    fn is_same(&self, place: usize, other: &Self, other_place: usize) -> bool {
        match (&self.id, &other.id) {
            (Some(own), Some(other)) => own == other,
            (None, None) => place == other_place && self.text == other.text,
            (Some(id), None) => *id == format!("{other_place}:{}", other.text),
            (None, Some(id)) => *id == format!("{place}:{}", self.text),
        }
    }
}

fn news(before: &[Task], now: &[Task]) -> Vec<TaskNews> {
    if before.is_empty() {
        let count = now.len();
        return (count > 0)
            .then_some(TaskNews::Created { count })
            .into_iter()
            .collect();
    }
    let news = now.iter().enumerate().filter_map(|(place, task)| {
        let mut before = before.iter().enumerate();
        let Some((_, old)) = before.rfind(|(old_place, old)| old.is_same(*old_place, task, place))
        else {
            let task = task.text.clone();
            return Some(TaskNews::Added { task });
        };
        if old.status() == task.status() {
            return None;
        }
        let text = task.text.clone();
        match task.status() {
            TaskStatus::Pending => None,
            TaskStatus::InProgress => Some(TaskNews::Started { task: text }),
            TaskStatus::Completed => Some(TaskNews::Completed { task: text }),
        }
    });
    news.collect()
}

pub(super) fn append(rows: &mut Lane, provider: &str, tasks: Vec<Task>, step: Step<'_>) {
    let list_of = |row: &Arc<Row>| match &row.content {
        Content::Tasks(list) if list.provider == provider => Some(list.clone()),
        _ => None,
    };
    let previous = rows.iter().rposition(|row| list_of(row).is_some());
    let before = previous.and_then(|index| list_of(&rows[index]));
    let news = news(before.as_ref().map_or(&[], |list| &list.tasks), &tasks);
    if news.is_empty() {
        if let Some(index) = previous {
            update(&mut rows[index], tasks, None, step);
        }
        return;
    }
    // Some agents write a list task by task. That is still one new list.
    let is_still_written = matches!(&news[..], [TaskNews::Added { .. }])
        && before.is_some_and(|list| matches!(list.news, TaskNews::Created { .. }))
        && tasks
            .iter()
            .all(|task| task.status() == TaskStatus::Pending);
    if is_still_written && previous.is_some_and(|index| index + 1 == rows.len()) {
        let news = TaskNews::Created { count: tasks.len() };
        if let Some(row) = rows.last_mut() {
            update(row, tasks, Some(news), step);
        }
        return;
    }
    let json = |value: serde_json::Result<String>| value.unwrap_or_default();
    let all = json(serde_json::to_string(&tasks));
    for news in news {
        let seed = format!("{provider}:{}:{all}", json(serde_json::to_string(&news)));
        let id = new_id("todo", &seed, step.time, rows.len());
        let list = TaskList {
            provider: provider.into(),
            tasks: tasks.clone(),
            news,
        };
        rows.push(Arc::new(Row::new(
            id,
            step.time,
            step.position,
            Content::Tasks(list),
        )));
    }
}

fn update(row: &mut Arc<Row>, tasks: Vec<Task>, news: Option<TaskNews>, step: Step<'_>) {
    let row = Arc::make_mut(row);
    row.time = step.time;
    row.advance(step.position);
    if let Content::Tasks(list) = &mut row.content {
        list.tasks = tasks;
        if let Some(news) = news {
            list.news = news;
        }
    }
}

/// The name of a tool in one way of writing.
pub(super) fn plain_name(name: &str) -> String {
    let is_gap = |char: char| char == '.' || char == '-' || is_space(char);
    let name = trim(name);
    let mut plain = String::new();
    let mut in_gap = false;
    for char in name.chars() {
        if !is_gap(char) {
            plain.push(char);
        } else if !in_gap {
            plain.push('_');
        }
        in_gap = is_gap(char);
    }
    plain.to_lowercase()
}

/// The task list that a tool call writes, for agents that keep one that way.
pub(super) fn tasks_of_call(plain_name: &str, input: Option<&Value>) -> Option<Vec<Task>> {
    let task = |text: &str, status: Option<TaskStatus>| Task {
        text: text.into(),
        completed: status == Some(TaskStatus::Completed),
        id: None,
        status: None,
        active_form: None,
    };
    let entries = |name| input?.as_object()?.get(name)?.as_array();
    match plain_name {
        "todowrite" | "todo_write" => {
            let tasks = entries("todos")?.iter().map(|entry| {
                let content = entry.get("content")?.as_str()?;
                let status = status_of(entry.get("status"))?;
                let active = match entry.get("activeForm") {
                    Some(form) => trim(form.as_str()?),
                    None => "",
                };
                let texts = [active, trim(content), content];
                let text = texts.into_iter().find(|text| !text.is_empty());
                Some(task(text.unwrap_or_default(), Some(status)))
            });
            tasks.collect()
        }
        "update_plan" => {
            let tasks = entries("plan")?.iter().map(|entry| {
                let text = trim(entry.get("step")?.as_str()?);
                Some(task(text, status_of(entry.get("status"))))
            });
            let tasks: Option<Vec<Task>> = tasks.collect();
            Some(
                tasks?
                    .into_iter()
                    .filter(|task| !task.text.is_empty())
                    .collect(),
            )
        }
        _ => None,
    }
}

fn status_of(value: Option<&Value>) -> Option<TaskStatus> {
    match value?.as_str()? {
        "pending" => Some(TaskStatus::Pending),
        "in_progress" => Some(TaskStatus::InProgress),
        "completed" => Some(TaskStatus::Completed),
        _ => None,
    }
}
