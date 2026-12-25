//! A small stand-in for a chat, in which a plugin can draw the tool calls.

use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{
    Context, Entity, FollowMode, FontWeight, Hsla, ListAlignment, ListState, Subscription, Window,
    div, list, px,
};
use paseo_ui::theme::ActiveTheme;
use serde_json::{Value, json};

use crate::engine::Ask;
use crate::plugin::{Plugin, draws};
use crate::view::Surface;

/// Something of a chat.
#[derive(Clone)]
pub enum Row {
    Prompt(String),
    Reply(String),
    /// A list of tasks as the agent Pi keeps it, with how far each is.
    Tasks {
        tasks: Vec<(String, Progress)>,
        is_running: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Pending,
    InProgress,
    Completed,
}

impl Progress {
    fn word(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
        }
    }
}

impl Row {
    /// As Paseo's protocol says it, and as much as a plugin sees.
    pub fn item(&self, at: usize) -> Value {
        match self {
            Self::Prompt(text) => json!({ "type": "user_message", "text": text }),
            Self::Reply(text) => json!({ "type": "assistant_message", "text": text }),
            Self::Tasks { tasks, is_running } => {
                let tasks: Vec<_> = tasks
                    .iter()
                    .enumerate()
                    .map(|(id, (text, progress))| {
                        json!({ "id": id, "subject": text, "status": progress.word() })
                    })
                    .collect();
                json!({
                    "type": "tool_call", "callId": format!("todo-{at}"), "name": "todo", "error": null,
                    "status": if *is_running { "running" } else { "completed" },
                    "detail": { "type": "unknown", "input": {}, "output": { "details": { "tasks": tasks } } },
                })
            }
        }
    }
}

pub struct Chat {
    rows: Vec<Row>,
    list: ListState,
    plugin: Option<Entity<Plugin>>,
    surfaces: HashMap<usize, Entity<Surface>>,
    _heard: Option<Subscription>,
}

impl Chat {
    /// Without a plugin it draws all itself.
    pub fn new(plugin: Option<Entity<Plugin>>, cx: &mut Context<Self>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(400.)).measure_all();
        list.set_follow_mode(FollowMode::Tail);
        let heard = plugin.as_ref().map(|plugin| {
            // What a plugin draws may have another height now.
            cx.observe(plugin, |this, _, cx| {
                for at in this.surfaces.keys() {
                    this.list.remeasure_items(*at..at + 1);
                }
                cx.notify();
            })
        });
        Self {
            rows: Vec::new(),
            list,
            plugin,
            surfaces: HashMap::new(),
            _heard: heard,
        }
    }

    pub fn push(&mut self, row: Row, cx: &mut Context<Self>) {
        let at = self.rows.len();
        self.rows.push(row);
        self.list.splice(at..at, 1);
        self.tell(at, cx);
    }

    pub fn change(&mut self, at: usize, change: impl FnOnce(&mut Row), cx: &mut Context<Self>) {
        change(&mut self.rows[at]);
        self.list.remeasure_items(at..at + 1);
        self.tell(at, cx);
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    fn tell(&mut self, at: usize, cx: &mut Context<Self>) {
        cx.notify();
        let Some(plugin) = &self.plugin else {
            return;
        };
        let name = format!("row {at}");
        // As in Paseo, the plugin is asked about everything.
        let streams = at + 1 == self.rows.len();
        plugin.read(cx).ask(Ask::Show {
            surface: name.clone(),
            item: self.rows[at].item(at).to_string(),
            phase: if streams { "streaming" } else { "complete" },
        });
        if matches!(self.rows[at], Row::Tasks { .. }) {
            self.surfaces.entry(at).or_insert_with(|| {
                cx.new(|cx| Surface::new(plugin.clone(), &name, |div| div.flex_col(), cx))
            });
        }
    }

    fn row(&self, at: usize, cx: &Context<Self>) -> gpui::AnyElement {
        let colors = &cx.theme().colors;
        let frame = div().w_full().px_6().pb_4();
        // Paseo folds up the tool calls that are done, under a line that says how many there were.
        let frame = match &self.rows[at] {
            Row::Tasks { is_running, .. } if !is_running => frame.pt(px(48.)).pl(px(45.)),
            _ => frame,
        };
        if let (Some(surface), Some(plugin)) = (self.surfaces.get(&at), &self.plugin)
            && draws(plugin, &format!("row {at}"), cx)
        {
            return frame.child(surface.clone()).into_any_element();
        }
        match &self.rows[at] {
            Row::Prompt(text) => frame
                .pt_8()
                .pb(px(48.))
                .flex()
                .justify_end()
                .text_size(px(15.))
                .line_height(px(21.))
                .child(
                    div()
                        .p_4()
                        .rounded(px(16.))
                        .rounded_tr(px(2.))
                        .bg(colors.surface3)
                        .child(text.clone()),
                )
                .into_any_element(),
            Row::Reply(text) => frame
                .text_size(px(15.))
                .line_height(px(21.))
                .child(text.clone())
                .into_any_element(),
            Row::Tasks { tasks, .. } => frame.child(card(tasks, cx)).into_any_element(),
        }
    }
}

/// The same card that the plugin draws.
fn card(tasks: &[(String, Progress)], cx: &Context<Chat>) -> gpui::Div {
    let colors = &cx.theme().colors;
    let is_done = |progress: &Progress| *progress == Progress::Completed;
    let done = tasks
        .iter()
        .filter(|(_, progress)| is_done(progress))
        .count();
    let line = |div: gpui::Div| div.line_height(px(16.));
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded(px(10.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.surface1)
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    line(div())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Pi tasks"),
                )
                .child(
                    line(div())
                        .text_color(colors.foreground_muted)
                        .child(format!("{done}/{}", tasks.len())),
                ),
        )
        .children(tasks.iter().map(|(text, progress)| {
            let (mark, color): (_, Hsla) = match progress {
                Progress::Completed => ("✓", colors.signals.status_success.into()),
                Progress::InProgress => ("◐", colors.accent.into()),
                Progress::Pending => ("○", colors.foreground_muted.into()),
            };
            let words = if is_done(progress) {
                colors.foreground_muted
            } else {
                colors.foreground
            };
            div()
                .flex()
                .gap_2()
                .child(line(div()).text_color(color).child(mark))
                .child(line(div()).flex_1().text_color(words).child(text.clone()))
        }))
}

impl Render for Chat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = cx.processor(|this, at: usize, _, cx| this.row(at, cx));
        list(self.list.clone(), row).size_full()
    }
}
