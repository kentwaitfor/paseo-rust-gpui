//! Terminals: opening, showing, typing, renaming and ending them.

use std::sync::Arc;

use paseo_protocol::{
    CaptureTerminalRequest, CaptureTerminalResponse, CaptureTerminalResponsePayload,
    CreateTerminalRequest, CreateTerminalResponse, CreateTerminalResponsePayload,
    CreateTerminalResponsePayloadTerminal, KillTerminalResponse, KillTerminalResponsePayload,
    RenameTerminalRequest, RenameTerminalResponse, RenameTerminalResponsePayload,
    SessionInboundMessage as Request, SessionOutboundMessage, SubscribeTerminalRequest,
    SubscribeTerminalResponse, SubscribeTerminalResponsePayload,
    SubscribeTerminalResponsePayloadOption, SubscribeTerminalResponsePayloadOption2,
    TerminalDefaultColors, TerminalInput, TerminalInputMessage as Input,
    TerminalInputMessagePaletteIntent, TerminalInputMessageResizeIntent,
};
use paseo_screen::Palette;
use paseo_terminals::Id;

use super::{Reply, failed, not_done};
use crate::connections::outbox::{NoSlot, Outbox};
use crate::connections::terminal_streams::{Received, Slot, show, size};
use crate::connections::{Daemon, lists};
use crate::terminal_worker::Newer;
use crate::terminals::{Intent, Shown, Wish};

/// The longest title, in UTF-16 units.
const LONGEST_TITLE: usize = 200;

/// Said to a client that names its subscriptions, but leaves one without its name.
pub const NEEDS_NAME: &str = "Release subscriptions using the server-assigned subscription ID";
/// Said to a client that follows a list without a way to answer it.
pub const NEEDS_REQUEST_ID: &str = "Owned subscriptions require a requestId";
pub const NOT_WHOLE: &str = "cwd must be absolute path";

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    text: &str,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    let answer = match request {
        Request::ListTerminalsRequest(request) => {
            let cwd = request.cwd.as_deref();
            let cwd = cwd.filter(|_| request.workspace_id.is_none());
            if cwd.is_some_and(|cwd| !cwd.starts_with('/')) {
                outbox.frame(not_done(text, NOT_WHOLE)).await;
                outbox.log(&format!("Error: {NOT_WHOLE}")).await;
                return Ok(Reply::Nothing);
            }
            if let Some(newer) = daemon.terminals.newer() {
                return Ok(held(text, newer));
            }
            lists::terminals_once(daemon, *request).await
        }
        Request::CreateTerminalRequest(request) => {
            return Ok(create(daemon, *request, text, outbox).await);
        }
        Request::SubscribeTerminalRequest(request) => {
            subscribe(daemon, *request, outbox).await;
            return Ok(Reply::Nothing);
        }
        Request::UnsubscribeTerminalRequest(request) => {
            if outbox.form.old.is_some() {
                outbox.leave_all_of(&Id::new(&request.terminal_id));
            } else {
                outbox.log(&format!("Error: {NEEDS_NAME}")).await;
            }
            return Ok(Reply::Nothing);
        }
        Request::TerminalInput(request) => {
            input(daemon, *request, outbox);
            return Ok(Reply::Nothing);
        }
        Request::TerminalRenameRequest(request) => rename(daemon, *request).await,
        Request::KillTerminalRequest(request) => {
            let id = Id::new(&request.terminal_id);
            let ended = daemon.terminals.end(&id, &outbox.session.id).await;
            if let Err(error) = &ended {
                tracing::error!(%error, terminal = %id, "cannot end a terminal");
            }
            let response = KillTerminalResponse {
                r#type: Default::default(),
                payload: KillTerminalResponsePayload {
                    terminal_id: request.terminal_id,
                    success: ended.is_ok(),
                    request_id: request.request_id,
                },
            };
            SessionOutboundMessage::KillTerminalResponse(Box::new(response))
        }
        Request::CaptureTerminalRequest(request) => capture(daemon, *request).await,
        other => return Err(other),
    };
    Ok(answer.into())
}

/// The client has to know that there are terminals, and why it does not see them.
fn held(text: &str, by: &Newer) -> Reply {
    failed(text, Newer::CODE, by.to_string()).into()
}

async fn create(
    daemon: &Daemon,
    request: CreateTerminalRequest,
    text: &str,
    outbox: &Outbox,
) -> Reply {
    let request_id = request.request_id.clone();
    let (terminal, error) = match open(daemon, request, outbox).await {
        Ok(Shown { opened, title, .. }) => {
            let terminal = CreateTerminalResponsePayloadTerminal {
                created_at: None,
                is_script: None,
                id: opened.id.to_string(),
                name: opened.name,
                cwd: opened.cwd,
                workspace_id: Some(opened.workspace),
                title,
                activity: Some(None),
            };
            (Some(terminal), None)
        }
        Err(NotOpened::Newer(newer)) => return held(text, &newer),
        Err(NotOpened::Because(error)) => (None, Some(error)),
    };
    let response = CreateTerminalResponse {
        r#type: Default::default(),
        payload: CreateTerminalResponsePayload {
            terminal,
            error,
            request_id,
        },
    };
    SessionOutboundMessage::CreateTerminalResponse(Box::new(response)).into()
}

enum NotOpened {
    Newer(Newer),
    Because(String),
}

impl From<String> for NotOpened {
    fn from(why: String) -> Self {
        Self::Because(why)
    }
}

impl From<&str> for NotOpened {
    fn from(why: &str) -> Self {
        Self::Because(why.into())
    }
}

async fn open(
    daemon: &Daemon,
    request: CreateTerminalRequest,
    outbox: &Outbox,
) -> Result<Shown, NotOpened> {
    if let Some(agent) = request.agent_id.filter(|agent| !agent.is_empty()) {
        return Err(
            format!("Agent-backed terminals are no longer supported for agent {agent}").into(),
        );
    }
    let places = daemon.workspaces.places().await;
    let workspace = match request.workspace_id {
        Some(workspace) => workspace,
        // Older clients only name the folder.
        None => places
            .workspace_of(&request.cwd)
            .unwrap_or_default()
            .to_owned(),
    };
    if workspace.is_empty() {
        return Err("workspaceId is required".into());
    }
    if !places.has(&workspace) {
        return Err(format!("Workspace {workspace} is not active or does not exist").into());
    }
    if let Some(newer) = daemon.terminals.newer() {
        return Err(NotOpened::Newer(newer.clone()));
    }
    if !request.cwd.starts_with('/') {
        return Err(NOT_WHOLE.into());
    }
    let command = request.command.filter(|command| !command.is_empty());
    let wish = Wish {
        cwd: request.cwd,
        workspace,
        name: request.name,
        title: None,
        environment: Default::default(),
        command: command.map(|command| (command, request.args.unwrap_or_default())),
        palette: request.default_colors.as_ref().map(palette),
        size: request
            .size
            .map(|asked| size(asked.cols as f64, asked.rows as f64)),
    };
    let opened = daemon.terminals.open(wish, outbox.id).await;
    opened.map_err(|error| {
        tracing::error!(%error, "cannot open a terminal");
        error.to_string().into()
    })
}

fn palette(colors: &TerminalDefaultColors) -> Palette {
    Palette::from_hex(
        Some(&colors.foreground),
        Some(&colors.background),
        colors.cursor.as_deref(),
    )
}

/// The client hears that it is let in, and then what the terminal shows.
async fn subscribe(daemon: &Arc<Daemon>, request: SubscribeTerminalRequest, outbox: &Outbox) {
    let id = Id::new(&request.terminal_id);
    let watched = daemon.terminals.watch(&id, &outbox.session.id);
    let watched = watched.ok_or("Terminal not found").and_then(|watched| {
        let seat = outbox.follow_terminal(id.clone()).map_err(|NoSlot| {
            tracing::warn!(terminal = %id, "a client shows too many terminals");
            "No terminal stream slots available"
        });
        Ok((watched, seat?))
    });
    // Newer clients claim the size apart from this.
    let asked = request.restore.as_ref();
    if let Some(asked) = asked.and_then(|asked| asked.size.as_ref())
        && outbox.form.old.is_some()
    {
        let size = size(asked.cols as f64, asked.rows as f64);
        let terminals = &daemon.terminals;
        terminals.resize(&id, size, Intent::Claim, outbox.id);
    }
    let payload = match &watched {
        Ok((_, seat)) => SubscribeTerminalResponsePayload::Option(Box::new(
            SubscribeTerminalResponsePayloadOption {
                terminal_id: request.terminal_id,
                slot: seat.slot.0.into(),
                subscription_id: seat.subscription.clone(),
                error: (),
                request_id: request.request_id,
            },
        )),
        Err(error) => SubscribeTerminalResponsePayload::Option_(Box::new(
            SubscribeTerminalResponsePayloadOption2 {
                terminal_id: request.terminal_id,
                error: (*error).into(),
                request_id: request.request_id,
            },
        )),
    };
    let response = SubscribeTerminalResponse {
        r#type: Default::default(),
        payload,
    };
    let response = SessionOutboundMessage::SubscribeTerminalResponse(Box::new(response));
    outbox.send(response).await;
    if let Ok((watched, seat)) = watched {
        show(daemon, outbox, seat, request.restore.as_ref(), watched);
    }
}

fn input(daemon: &Daemon, request: TerminalInput, outbox: &Outbox) {
    let id = Id::new(&request.terminal_id);
    let terminals = &daemon.terminals;
    if !terminals.has(&id) {
        tracing::warn!(terminal = %id, "no such terminal for input");
        return;
    }
    match request.message {
        Input::Input(input) => terminals.input(&id, &input.data),
        Input::Resize(asked) => {
            let intent = match asked.intent {
                // Older clients do not say it.
                None | Some(TerminalInputMessageResizeIntent::Claim) => Intent::Claim,
                Some(TerminalInputMessageResizeIntent::Update) => Intent::Update,
            };
            let size = size(asked.cols.0, asked.rows.0);
            terminals.resize(&id, size, intent, outbox.id);
        }
        Input::Palette(asked) => {
            let intent = match asked.intent {
                None | Some(TerminalInputMessagePaletteIntent::Claim) => Intent::Claim,
                Some(TerminalInputMessagePaletteIntent::Update) => Intent::Update,
            };
            let palette = palette(&asked.default_colors);
            terminals.set_palette(&id, palette, intent, outbox.id);
        }
        // Paseo does nothing with it either.
        Input::Mouse(_) => {}
    }
}

/// Input that came as bytes.
pub fn typed(daemon: &Daemon, slot: Slot, received: Received, outbox: &Outbox) {
    let Some(id) = outbox.terminal_at(slot) else {
        return;
    };
    match received {
        Received::Input(text) => daemon.terminals.input(&id, &text),
        Received::Resize(size, intent) => {
            daemon.terminals.resize(&id, size, intent, outbox.id);
        }
        Received::Other => {}
    }
}

async fn rename(daemon: &Daemon, request: RenameTerminalRequest) -> SessionOutboundMessage {
    let title = request.title.trim();
    let id = Id::new(&request.terminal_id);
    let error = if title.is_empty() {
        Some("Title is required")
    } else if title.encode_utf16().count() > LONGEST_TITLE {
        Some("Title is too long")
    } else {
        match daemon.terminals.rename(&id, title).await {
            Ok(true) => None,
            Ok(false) => Some("Terminal not found"),
            Err(error) => {
                tracing::warn!(%error, terminal = %id, "cannot rename a terminal");
                Some("Unable to rename terminal")
            }
        }
    };
    let response = RenameTerminalResponse {
        r#type: Default::default(),
        payload: RenameTerminalResponsePayload {
            request_id: request.request_id,
            success: error.is_none(),
            error: error.map(str::to_owned),
        },
    };
    SessionOutboundMessage::TerminalRenameResponse(Box::new(response))
}

/// An unknown terminal has no lines.
async fn capture(daemon: &Daemon, request: CaptureTerminalRequest) -> SessionOutboundMessage {
    let id = Id::new(&request.terminal_id);
    let found = daemon
        .terminals
        .lines(&id, request.start, request.end)
        .await;
    let found = found.unwrap_or_else(|error| {
        tracing::error!(%error, terminal = %id, "cannot read a terminal");
        Default::default()
    });
    let response = CaptureTerminalResponse {
        r#type: Default::default(),
        payload: CaptureTerminalResponsePayload {
            terminal_id: request.terminal_id,
            lines: found.lines,
            total_lines: i64::try_from(found.total).unwrap_or(i64::MAX),
            request_id: request.request_id,
        },
    };
    SessionOutboundMessage::CaptureTerminalResponse(Box::new(response))
}
