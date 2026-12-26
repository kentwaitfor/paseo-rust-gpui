//! Sends a notice to phones if no client can notify the user.

use std::sync::Arc;

use paseo_core::agents::{Reason, notices};
use paseo_core::pushes::{Kind, Message};
use paseo_terminals::Attention;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::Daemon;
use crate::updates::{Notice, TerminalNotice, Told, Update};

/// Runs until the daemon ends.
pub fn follow(daemon: Arc<Daemon>) {
    let (queue, mut waiting) = mpsc::unbounded_channel();
    daemon.updates.listen(move |update| match &**update {
        Update::Notice(_) | Update::TerminalNotice(_) => queue.send(Arc::clone(update)).is_ok(),
        _ => !queue.is_closed(),
    });
    tokio::spawn(async move {
        while let Some(update) = waiting.recv().await {
            let Some((message, kind)) = for_phones(&update, &daemon).await else {
                continue;
            };
            let daemon = Arc::clone(&daemon);
            tokio::spawn(async move { daemon.pushes.send(&message, kind).await });
        }
    });
}

/// `None` if the user is at a client, or if this is no notice.
async fn for_phones(update: &Update, daemon: &Daemon) -> Option<(Message, Kind)> {
    let server = &daemon.identity.server_id;
    match update {
        Update::Notice(notice) => {
            (daemon.screens.told(notice) == Told::Phones).then(|| about_agent(notice, server))
        }
        Update::TerminalNotice(notice) => {
            let places = daemon.workspaces.places().await;
            let told = daemon.screens.told_of_terminal(notice, &places);
            (told == Told::Phones).then(|| about_terminal(notice, server))
        }
        _ => None,
    }
}

fn about_agent(notice: &Notice, server: &str) -> (Message, Kind) {
    let (kind, reason) = match notice.reason {
        Reason::Permission => (Kind::AgentPermission, "permission"),
        Reason::Error => (Kind::AgentError, "error"),
        Reason::Finished => (Kind::AgentFinished, "finished"),
    };
    let data = json!({
        "serverId": server,
        "workspaceId": notice.workspace,
        "agentId": notice.agent,
        "reason": reason,
    });
    let title = notices::title(notice.reason);
    (message(title, &notice.text, data), kind)
}

fn about_terminal(notice: &TerminalNotice, server: &str) -> (Message, Kind) {
    let kind = match notice.reason {
        Attention::Finished => Kind::TerminalFinished,
        Attention::NeedsInput => Kind::TerminalNeedsInput,
    };
    let terminal = &notice.terminal;
    let data = json!({
        "serverId": server,
        "terminalId": terminal.id.to_string(),
        "cwd": terminal.cwd,
        "workspaceId": terminal.workspace,
    });
    (message(notice.title(), &terminal.name, data), kind)
}

fn message(title: &str, body: &str, data: Value) -> Message {
    let data = match data {
        Value::Object(data) => data,
        _ => Default::default(),
    };
    Message {
        title: title.into(),
        body: body.into(),
        data,
    }
}
