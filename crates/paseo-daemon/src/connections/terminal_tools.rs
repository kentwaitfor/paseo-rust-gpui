//! Lets agents use terminals, and the scripts of a workspace.

use paseo_core::workspaces::Wishes;
use paseo_terminals::Id;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::script_requests;
use super::tool_requests::{Tools, done};
use crate::agent_tools::{Outcome, keys};
use crate::terminals::{Shown, Wish};

/// What the original says when `start` has a fraction.
const NO_SUCH_LINE: &str = "Cannot read properties of undefined (reading 'translateToString')";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scripts {
    workspace_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Script {
    workspace_id: String,
    script_name: String,
}

#[derive(Deserialize)]
pub struct Where {
    cwd: Option<String>,
    all: Option<bool>,
}

#[derive(Deserialize)]
pub struct New {
    cwd: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct One {
    terminal_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    terminal_id: String,
    start: Option<f64>,
    end: Option<f64>,
    scrollback: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Keys {
    terminal_id: String,
    keys: String,
    literal: Option<bool>,
}

fn summary(shown: &Shown) -> Value {
    let opened = &shown.opened;
    json!({ "id": opened.id.to_string(), "name": opened.name, "cwd": opened.cwd })
}

fn missing(id: &Id) -> String {
    format!("Terminal {id} not found")
}

impl Tools {
    pub(super) async fn scripts(&self, asked: Scripts) -> Outcome {
        let scripts = script_requests::all(&self.daemon, &asked.workspace_id).await;
        let scripts = scripts.map_err(|error| error.to_string())?;
        Ok(json!({ "scripts": scripts }))
    }

    pub(super) async fn start_script(&self, asked: Script) -> Outcome {
        let (id, name) = (&asked.workspace_id, &asked.script_name);
        let script = script_requests::started(&self.daemon, id, name).await;
        let script = script.map_err(|error| error.to_string())?;
        Ok(json!({ "script": script }))
    }

    pub(super) async fn stop_script(&self, asked: Script) -> Outcome {
        let (id, name) = (&asked.workspace_id, &asked.script_name);
        let script = script_requests::stopped(&self.daemon, id, name).await;
        let script = script.map_err(|error| error.to_string())?;
        Ok(json!({ "script": script }))
    }

    pub(super) async fn terminals(&self, asked: Where) -> Outcome {
        let terminals = &self.daemon.terminals;
        let found = if asked.all == Some(true) {
            terminals.all()
        } else {
            let caller = self.calling().await?;
            terminals.below(&self.folder(asked.cwd.as_deref(), caller.as_ref())?)
        };
        Ok(json!({ "terminals": found.iter().map(summary).collect::<Vec<_>>() }))
    }

    /// The terminal belongs to the caller's workspace, wherever its folder is.
    pub(super) async fn open_terminal(&self, asked: New) -> Outcome {
        let caller = self.calling().await?;
        let cwd = self.folder(asked.cwd.as_deref(), caller.as_ref())?;
        let workspace = match caller.and_then(|caller| caller.workspace_id) {
            Some(workspace) => workspace,
            None => {
                let workspaces = &self.daemon.workspaces;
                let made = workspaces.create_for_agent(&cwd, Wishes::default()).await;
                let made = made.map_err(|error| error.to_string())?;
                made.workspace.workspace_id
            }
        };
        let name = asked.name.as_deref().map(str::trim);
        let wish = Wish {
            cwd,
            workspace,
            name: name.filter(|name| !name.is_empty()).map(str::to_owned),
            title: None,
            environment: Default::default(),
            command: None,
            palette: None,
            size: None,
        };
        // No client owns its colors.
        let opened = self.daemon.terminals.open(wish, Uuid::nil()).await;
        Ok(summary(&opened.map_err(|error| error.to_string())?))
    }

    pub(super) fn kill_terminal(&self, asked: One) -> Outcome {
        let id = self.known(&asked.terminal_id)?;
        self.daemon.terminals.kill(&id);
        done()
    }

    pub(super) async fn capture(&self, asked: Part) -> Outcome {
        let id = self.known(&asked.terminal_id)?;
        let start = match asked.scrollback {
            Some(true) => Some(0.0),
            _ => asked.start,
        };
        if start.is_some_and(|start| start.fract() != 0.0) {
            return Err(NO_SUCH_LINE.into());
        }
        let whole = |line: f64| line.floor() as i64;
        let terminals = &self.daemon.terminals;
        let lines = terminals.lines(&id, start.map(whole), asked.end.map(whole));
        let found = lines.await.map_err(|error| error.to_string())?;
        Ok(json!({
            "terminalId": asked.terminal_id,
            "lines": found.lines,
            "totalLines": found.total,
        }))
    }

    pub(super) fn send_keys(&self, asked: Keys) -> Outcome {
        let id = Id::new(&asked.terminal_id);
        let terminals = &self.daemon.terminals;
        let modes = terminals.input_modes(&id).ok_or_else(|| missing(&id))?;
        let text = match asked.literal {
            Some(true) => asked.keys,
            _ => keys::sent(&asked.keys, modes),
        };
        terminals.input(&id, &text);
        done()
    }

    fn known(&self, id: &str) -> Result<Id, String> {
        let id = Id::new(id);
        match self.daemon.terminals.has(&id) {
            true => Ok(id),
            false => Err(missing(&id)),
        }
    }
}
