//! The task list of an agent.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, SharedString, Window, div};
use paseo_client::chat::{Task, TaskList, TaskNews, TaskStatus};
use paseo_ui::font;
use paseo_ui::icon::Icon;
use paseo_ui::task::Stage;
use paseo_ui::theme::ActiveTheme;

use crate::badge::{Act, Badge, Shape};
use crate::names;

pub(crate) fn tasks(
    id: &str,
    list: &TaskList,
    is_open: bool,
    toggle: Act,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let (label, about, icon) = match &list.news {
        TaskNews::Created { count } => {
            (format!("Created {count} tasks"), None, Icon::SquareCheckBig)
        }
        TaskNews::Added { task } => ("Added".into(), Some(task), Icon::Plus),
        TaskNews::Started { task } => ("Started".into(), Some(task), Icon::CircleDot),
        TaskNews::Completed { task } => ("Completed".into(), Some(task), Icon::Check),
    };
    Badge {
        name: names::tasks(id),
        label: label.into(),
        about: about
            .filter(|about| !about.is_empty())
            .map(SharedString::from),
        icon,
        is_running: false,
        has_failed: false,
        is_open,
        shape: Shape::Card,
        toggle: Some(toggle),
        open_file: None,
        details: is_open.then(|| all(&list.tasks, window, cx).into_any_element()),
    }
    .into_any_element()
}

fn all(tasks: &[Task], window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let list = div()
        .p_2()
        .flex()
        .flex_col()
        .gap_1()
        .text_size(theme.font_sizes.base)
        .line_height(font::line_height(theme.font_sizes.base, window))
        .text_color(theme.colors.foreground_muted);
    if tasks.is_empty() {
        return list.child("No tasks yet.");
    }
    list.children(tasks.iter().map(|task| row(task, window, cx)))
}

fn row(task: &Task, window: &Window, cx: &App) -> Div {
    let stage = match task.status() {
        TaskStatus::Pending => Stage::Waiting,
        TaskStatus::InProgress => Stage::Running,
        TaskStatus::Completed => Stage::Done,
    };
    paseo_ui::task::task(task.label(), stage, window, cx)
}
