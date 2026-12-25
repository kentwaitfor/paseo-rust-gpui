//! What an agent has set itself to do, above its message box.

use paseo_client::chat::{Task, TaskStatus};

use super::*;

fn task(text: &str, status: TaskStatus) -> Task {
    Task {
        text: text.into(),
        completed: status == TaskStatus::Completed,
        id: None,
        status: Some(status),
        active_form: Some(format!("Doing {text}")),
    }
}

impl App {
    fn with_tasks(size: Size<Pixels>) -> Self {
        let mut app = Self::open(size);
        app.tell(vec![
            agent("a", "one", &json!({})),
            agent("b", "one", &json!({})),
        ]);
        app
    }

    fn show_tasks(&mut self, agent: &str, tasks: Vec<Task>) {
        let mut open = OpenChat::default();
        open.is_synced = true;
        open.tasks = tasks;
        self.follow_open(agent, Status::Ready, open);
    }

    fn progress(&mut self) -> Option<String> {
        self.driver.heard(&list::TASKS)?.label
    }

    fn line(&mut self, at: usize) -> Option<String> {
        self.driver.heard(&Name::of(list::TASK, at))?.label
    }
}

fn three() -> Vec<Task> {
    vec![
        task("one", TaskStatus::Completed),
        task("two", TaskStatus::InProgress),
        task("three", TaskStatus::Pending),
    ]
}

#[test]
fn the_tasks_of_an_agent_are_above_its_box() {
    let mut app = App::with_tasks(WIDE);
    app.driver.click(&row("one"));
    app.driver.click(&agent_tab("a"));
    app.show_tasks("a", vec![]);
    assert_eq!(app.progress(), None);

    app.show_tasks("a", three());
    assert_eq!(app.progress().as_deref(), Some("1/3 tasks"));
    app.driver.click(&list::TASKS);
    let lines = [0, 1, 2].map(|at| app.line(at).unwrap_or_default());
    assert_eq!(lines, ["one", "Doing two", "three"]);
    app.driver.click(&Name::of(list::TASK, 1));
    assert!(
        app.is_there(&list::TASKS_PANEL),
        "there is nothing to choose"
    );

    // It follows the agent while it is open.
    let mut later = three();
    later[1] = task("two", TaskStatus::Completed);
    app.show_tasks("a", later);
    assert_eq!(app.progress().as_deref(), Some("2/3 tasks"));
    assert_eq!(app.line(1).as_deref(), Some("two"));

    app.show_tasks("a", vec![]);
    assert!(!app.is_there(&list::TASKS_PANEL));
    assert_eq!(app.progress(), None);
}

#[test]
fn the_tasks_go_with_their_agent() {
    let mut app = App::with_tasks(WIDE);
    app.driver.click(&row("one"));
    app.driver.click(&agent_tab("a"));
    app.show_tasks("a", three());
    app.driver.click(&list::TASKS);
    app.driver.click(&agent_tab("b"));
    app.show_tasks("b", vec![]);
    assert!(!app.is_there(&list::TASKS_PANEL));
    assert_eq!(app.progress(), None);
}
