//! Claude's list of things to do. Older tools replace the whole list, newer ones change one task.

use std::collections::HashMap;

use indexmap::IndexMap;
use paseo_core::timeline::{Item, Task};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Tasks {
    tasks: IndexMap<String, Task>,
    /// Calls that count once Claude Code confirms them.
    calls: HashMap<String, (Change, Value)>,
}

#[derive(Clone, Copy)]
enum Change {
    Create,
    Update,
    List,
}

impl Tasks {
    /// Looks at a message for changes to the list.
    pub fn look(&mut self, message: &Value) -> Option<Item> {
        let blocks = message["message"]["content"].as_array()?;
        let mut changed = false;
        for block in blocks.iter().filter(|block| block["type"] == "tool_use") {
            let (Some(id), input) = (text(&block["id"]), &block["input"]) else {
                continue;
            };
            let change = match block["name"].as_str() {
                Some("TodoWrite") => {
                    self.replace(&input["todos"], |index| Some(format!("legacy:{index}")));
                    changed = true;
                    continue;
                }
                Some("TaskCreate") => Change::Create,
                Some("TaskUpdate") => Change::Update,
                Some("TaskList") => Change::List,
                _ => continue,
            };
            self.calls.insert(id, (change, input.clone()));
        }
        let result = blocks.iter().find(|block| block["type"] == "tool_result");
        let call = result.and_then(|result| self.calls.remove(result["tool_use_id"].as_str()?));
        if let Some((change, input)) = call {
            changed |= self
                .apply(change, &input, &message["tool_use_result"])
                .is_some();
        }
        changed.then(|| Item::Todo {
            items: self.tasks.values().cloned().collect(),
        })
    }

    /// `None` if nothing changed.
    fn apply(&mut self, change: Change, input: &Value, result: &Value) -> Option<()> {
        if result["success"] == false {
            return None;
        }
        match change {
            Change::Create => {
                let id = text(&result["task"]["id"]).or_else(|| text(&result["taskId"]))?;
                let named = text(&result["task"]["subject"]).or_else(|| text(&input["subject"]));
                let task = json!({
                    "id": id, "subject": named?, "activeForm": input["activeForm"],
                });
                self.tasks.insert(id, read(&task)?);
            }
            Change::Update => {
                let id = text(&input["taskId"]).or_else(|| text(&result["taskId"]))?;
                let task = self.tasks.get_mut(&id)?;
                let status = Some(&input["status"]).filter(|status| !status.is_null());
                let status = status.unwrap_or(&result["statusChange"]["to"]);
                if !status.is_null() {
                    let Some(status) = known_status(status) else {
                        self.tasks.shift_remove(&id);
                        return Some(());
                    };
                    task.completed = status == "completed";
                    task.status = Some(status.into());
                }
                if let Some(text) = text(&input["subject"]) {
                    task.text = text;
                }
                if let Some(form) = text(&input["activeForm"]) {
                    task.active_form = Some(form);
                }
            }
            Change::List => {
                result["tasks"].as_array()?;
                self.replace(&result["tasks"], |_| None);
            }
        }
        Some(())
    }

    /// `name` names a task that has no name. Without one it is left out.
    fn replace(&mut self, list: &Value, name: impl Fn(usize) -> Option<String>) {
        self.tasks.clear();
        for (index, task) in list.as_array().into_iter().flatten().enumerate() {
            let Some(mut task) = read(task) else { continue };
            if let Some(id) = task.id.take().or_else(|| name(index)) {
                task.id = Some(id.clone());
                self.tasks.insert(id, task);
            }
        }
    }
}

fn read(task: &Value) -> Option<Task> {
    let either = |names: [&str; 2]| names.iter().find_map(|name| text(&task[*name]));
    let status = known_status(&task["status"])?;
    Some(Task {
        id: either(["id", "taskId"]),
        text: either(["subject", "content"]).or_else(|| text(&task["text"]))?,
        status: Some(status.into()),
        completed: status == "completed",
        active_form: either(["activeForm", "active_form"]),
    })
}

/// `None` if the task was removed.
fn known_status(status: &Value) -> Option<&str> {
    match status.as_str() {
        Some("deleted") => None,
        Some(status @ ("completed" | "in_progress")) => Some(status),
        _ => Some("pending"),
    }
}

fn text(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, input: Value) -> Value {
        json!({ "message": { "content": [
            { "type": "tool_use", "id": "t", "name": name, "input": input },
        ] } })
    }

    fn result(result: Value) -> Value {
        json!({ "message": { "content": [{ "type": "tool_result", "tool_use_id": "t" }] },
                "tool_use_result": result })
    }

    fn shown(item: Option<Item>) -> Value {
        serde_json::to_value(item.unwrap()).unwrap()["items"].take()
    }

    #[test]
    fn the_older_tool_replaces_the_list_at_once() {
        let mut tasks = Tasks::default();
        let todos = json!({ "todos": [
            { "content": " Test ", "status": "in_progress", "activeForm": "Testing" },
            { "content": "" },
        ] });
        let list = shown(tasks.look(&call("TodoWrite", todos)));
        let expected = json!([{ "id": "legacy:0", "text": "Test", "status": "in_progress",
                                "completed": false, "activeForm": "Testing" }]);
        assert_eq!(list, expected);
    }

    #[test]
    fn a_change_counts_once_it_is_confirmed() {
        let mut tasks = Tasks::default();
        assert!(
            tasks
                .look(&call("TaskCreate", json!({ "subject": "Test" })))
                .is_none()
        );
        let created = shown(tasks.look(&result(json!({ "task": { "id": "1" } }))));
        assert_eq!(created[0]["status"], "pending");
        tasks.look(&call(
            "TaskUpdate",
            json!({ "taskId": "1", "status": "completed" }),
        ));
        assert!(tasks.look(&result(json!({ "success": false }))).is_none());
        tasks.look(&call(
            "TaskUpdate",
            json!({ "taskId": "1", "status": "completed" }),
        ));
        let done = shown(tasks.look(&result(json!({ "success": true }))));
        assert_eq!(done[0]["completed"], true);
        tasks.look(&call(
            "TaskUpdate",
            json!({ "taskId": "1", "status": "deleted" }),
        ));
        assert_eq!(shown(tasks.look(&result(json!({})))), json!([]));
    }
}
