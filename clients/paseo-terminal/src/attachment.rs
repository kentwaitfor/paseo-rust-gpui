//! Following one terminal of the daemon over one connection.
//!
//! When the connection is lost, the attachment is over, and a new one starts with the size that
//! the terminal has by then.

use paseo_protocol::{
    SessionInboundMessage, SubscribeTerminalRequest, SubscribeTerminalRequestRestore,
    SubscribeTerminalRequestRestoreMode, SubscribeTerminalRequestRestoreSize,
    SubscribeTerminalRequestType, SubscribeTerminalResponsePayload, TerminalDefaultColors,
    TerminalInput, TerminalInputMessage, TerminalInputMessageInput, TerminalInputMessageInputType,
    TerminalInputMessagePalette, TerminalInputMessagePaletteIntent,
    TerminalInputMessagePaletteType, TerminalInputMessageResize, TerminalInputMessageResizeIntent,
    TerminalInputMessageResizeType, TerminalInputType, TerminalStreamExitPayload,
};

use crate::claims::Intent;
use crate::size::Size;
use crate::stream::{self, Event, Slot};

/// The daemon's name for a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TerminalId(pub String);

/// Messages to a terminal.
impl TerminalId {
    pub fn input(&self, data: String) -> SessionInboundMessage {
        self.message(TerminalInputMessage::Input(Box::new(
            TerminalInputMessageInput {
                r#type: TerminalInputMessageInputType::default(),
                data,
            },
        )))
    }

    pub fn resize(&self, size: Size, intent: Intent) -> SessionInboundMessage {
        self.message(TerminalInputMessage::Resize(Box::new(
            TerminalInputMessageResize {
                r#type: TerminalInputMessageResizeType::default(),
                rows: paseo_protocol::Number(size.rows().into()),
                cols: paseo_protocol::Number(size.columns().into()),
                intent: Some(match intent {
                    Intent::Claim => TerminalInputMessageResizeIntent::Claim,
                    Intent::Update => TerminalInputMessageResizeIntent::Update,
                }),
            },
        )))
    }

    pub fn colors(&self, colors: TerminalDefaultColors, intent: Intent) -> SessionInboundMessage {
        self.message(TerminalInputMessage::Palette(Box::new(
            TerminalInputMessagePalette {
                r#type: TerminalInputMessagePaletteType::default(),
                default_colors: colors,
                intent: Some(match intent {
                    Intent::Claim => TerminalInputMessagePaletteIntent::Claim,
                    Intent::Update => TerminalInputMessagePaletteIntent::Update,
                }),
            },
        )))
    }

    fn message(&self, message: TerminalInputMessage) -> SessionInboundMessage {
        SessionInboundMessage::TerminalInput(Box::new(TerminalInput {
            r#type: TerminalInputType::default(),
            terminal_id: self.0.clone(),
            message,
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Attaching,
    Attached(Slot),
    /// The program ended, so the screen is to be emptied.
    Exited,
    /// With the daemon's reason.
    Failed(String),
}

#[derive(Debug)]
pub struct Attachment {
    terminal: TerminalId,
    state: State,
}

impl Attachment {
    /// What to say about a terminal whose program ended.
    pub const EXITED: &str = "Terminal exited";
    /// What to say if the daemon is too old to attach to.
    pub const TOO_OLD: &str = "Update the host to view terminals.";

    /// Begins to follow a terminal. The messages are to be sent in this order. `claims` has the
    /// size if this client may claim it.
    pub fn begin(
        terminal: TerminalId,
        history: u32,
        claims: Option<Size>,
    ) -> (
        Self,
        Option<SessionInboundMessage>,
        SubscribeTerminalRequest,
    ) {
        let request = SubscribeTerminalRequest {
            r#type: SubscribeTerminalRequestType::default(),
            terminal_id: terminal.0.clone(),
            // The connection fills it in.
            request_id: String::new(),
            restore: Some(SubscribeTerminalRequestRestore {
                mode: SubscribeTerminalRequestRestoreMode::VisibleSnapshot,
                scrollback_lines: Some(history.into()),
                size: claims.map(|size| SubscribeTerminalRequestRestoreSize {
                    rows: size.rows().into(),
                    cols: size.columns().into(),
                }),
            }),
        };
        let claim = claims.map(|size| terminal.resize(size, Intent::Claim));
        let state = State::Attaching;
        (Self { terminal, state }, claim, request)
    }

    pub fn terminal(&self) -> &TerminalId {
        &self.terminal
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn answered(&mut self, answer: &SubscribeTerminalResponsePayload) {
        self.state = match answer {
            SubscribeTerminalResponsePayload::Option(granted) => match Slot::new(granted.slot) {
                Some(slot) => State::Attached(slot),
                None => State::Failed(format!("Invalid terminal slot {}", granted.slot)),
            },
            SubscribeTerminalResponsePayload::Option_(refused) => {
                State::Failed(refused.error.clone())
            }
        };
    }

    pub fn failed(&mut self, reason: String) {
        self.state = State::Failed(reason);
    }

    pub fn ended(&mut self, exit: &TerminalStreamExitPayload) {
        if exit.terminal_id != self.terminal.0 {
            return;
        }
        self.state = match exit.error.as_deref() {
            None | Some("") => State::Exited,
            Some(reason) => State::Failed(reason.into()),
        };
    }

    /// What a frame says about this terminal. Nothing if it is about something else.
    pub fn read<'a>(&self, frame: &'a [u8]) -> Vec<Event<'a>> {
        match (stream::read(frame), &self.state) {
            (Some((slot, events)), State::Attached(own)) if slot == *own => events,
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use paseo_protocol::{
        SubscribeTerminalResponsePayloadOption, SubscribeTerminalResponsePayloadOption2,
    };

    use super::*;

    fn begun() -> Attachment {
        Attachment::begin(TerminalId("one".into()), 10_000, None).0
    }

    fn granted(slot: i64) -> SubscribeTerminalResponsePayload {
        SubscribeTerminalResponsePayload::Option(Box::new(SubscribeTerminalResponsePayloadOption {
            terminal_id: "one".into(),
            slot,
            subscription_id: None,
            error: (),
            request_id: "request".into(),
        }))
    }

    fn exit(terminal: &str, error: Option<&str>) -> TerminalStreamExitPayload {
        TerminalStreamExitPayload {
            subscription_id: None,
            terminal_id: terminal.into(),
            error: error.map(String::from),
        }
    }

    #[test]
    fn it_claims_the_size_before_it_attaches() {
        let size = Size::new(24, 80);
        let (_, claim, request) = Attachment::begin(TerminalId("one".into()), 500, size);
        assert_eq!(
            serde_json::to_value(claim).unwrap(),
            serde_json::json!({
                "type": "terminal_input",
                "terminalId": "one",
                "message": { "type": "resize", "rows": 24, "cols": 80, "intent": "claim" },
            })
        );
        assert_eq!(
            serde_json::to_value(request.restore).unwrap(),
            serde_json::json!({
                "mode": "visible-snapshot",
                "scrollbackLines": 500,
                "size": { "rows": 24, "cols": 80 },
            })
        );
    }

    #[test]
    fn it_reads_only_its_own_slot() {
        let mut attachment = begun();
        let frame = [1, 2, b'x'];
        assert_eq!(attachment.read(&frame), []);
        attachment.answered(&granted(2));
        assert_eq!(attachment.read(&frame), [Event::Output(b"x")]);
        assert_eq!(attachment.read(&[1, 3, b'x']), []);
    }

    #[test]
    fn it_tells_an_end_from_a_failure() {
        let mut attachment = begun();
        attachment.answered(&granted(2));
        attachment.ended(&exit("other", None));
        assert!(matches!(attachment.state(), State::Attached(_)));
        attachment.ended(&exit("one", None));
        assert_eq!(attachment.state(), &State::Exited);

        attachment.ended(&exit("one", Some("lost")));
        assert_eq!(attachment.state(), &State::Failed("lost".into()));
        let refused = SubscribeTerminalResponsePayloadOption2 {
            terminal_id: "one".into(),
            error: "Terminal not found".into(),
            request_id: "request".into(),
        };
        attachment.answered(&SubscribeTerminalResponsePayload::Option_(Box::new(
            refused,
        )));
        assert_eq!(
            attachment.state(),
            &State::Failed("Terminal not found".into())
        );
    }
}
