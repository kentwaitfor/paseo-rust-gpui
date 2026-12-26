//! What the user says to an agent, on its way to the daemon.

use std::time::Duration;

use paseo_protocol::{
    ActiveTurnBehavior, AgentActiveTurnBehavior, AgentAttachment, AgentProviderSwitchRequest,
    AgentProviderSwitchRequestActiveTurnBehavior, AgentProviderSwitchRequestType,
    AgentQueueSyncResponseMessagePayloadSnapshotMeta, QueuedAgentMessagePayload,
    QueuedAgentMessagePayloadState, QueuedMessageSender, QueuedMessageSenderUser,
    QueuedMessageSenderUserKind, QueuedProviderSwitch, SendAgentMessageRequest,
    SendAgentMessageRequestImagesItem, SendAgentMessageRequestType, UploadedFileAttachment,
    UploadedFileAttachmentRole, UploadedFileAttachmentType,
};
use serde_json::Value;

use crate::chat::{Picture, Time};
use crate::hello::ServerInfo;
use crate::questions::Failure;
use crate::synced::{AgentQueue, Collection, Overlay};
use crate::upload::{File, LARGEST_FILE};

/// A prompt as the user wrote it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    pub text: String,
    pub pictures: Vec<Picture>,
    pub attachments: Vec<AgentAttachment>,
    /// The agent goes on with another provider from this prompt on.
    pub switch: Option<Switch>,
}

/// The provider to go on with, and how. `None` leaves it to the provider.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Switch {
    pub provider: String,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub thinking: Option<String>,
    pub options: Option<Vec<(String, Value)>>,
}

/// When an agent gets a prompt that comes while it works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// Now. It stops its turn for it, or takes it into the turn.
    Now(ActiveTurnBehavior),
    /// After its turn, and after the prompts that wait already.
    Later,
}

/// The pictures of a prompt, in the form that the daemon takes.
#[derive(Debug, Clone, PartialEq)]
pub enum Pictures {
    /// The daemon has them already.
    Kept(Vec<UploadedFileAttachment>),
    /// Daemons before 0.18.2 only take them with the prompt.
    Within(Vec<SendAgentMessageRequestImagesItem>),
}

/// The request that takes a prompt to the daemon.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Prompt(SendAgentMessageRequest),
    Switch(AgentProviderSwitchRequest),
}

/// Whether the daemon keeps files that are pictures, so that they go before the prompt.
pub fn keeps_pictures(server: Option<&ServerInfo>) -> bool {
    server.is_some_and(|server| server.can("uploadedImageAttachments"))
}

/// The file of a picture. Fails if it is larger than the daemon takes.
pub fn file_of(picture: &Picture) -> Result<File, Failure> {
    let name = picture.name.as_deref().map(str::trim);
    let name = match name.filter(|name| !name.is_empty()) {
        Some(name) => name.to_owned(),
        None => {
            let end = match picture.mime.to_lowercase().as_str() {
                "image/jpeg" | "image/jpg" => ".jpg",
                "image/png" => ".png",
                "image/gif" => ".gif",
                "image/webp" => ".webp",
                _ => ".img",
            };
            format!("{}{end}", picture.id)
        }
    };
    let file = File {
        name,
        mime: picture.mime.clone(),
        bytes: picture.bytes.clone(),
    };
    check_size(&file)?;
    Ok(file)
}

pub fn check_size(file: &File) -> Result<(), Failure> {
    if file.bytes.len() > LARGEST_FILE {
        let why = format!("{} is too large (max 50MB)", file.name);
        return Err(Failure::NotAsked(why));
    }
    Ok(())
}

/// The pictures as part of the prompt.
pub fn within(pictures: &[Picture]) -> Pictures {
    let pictures = pictures
        .iter()
        .map(|picture| SendAgentMessageRequestImagesItem {
            data: base64(&picture.bytes),
            mime_type: picture.mime.clone(),
        });
    Pictures::Within(pictures.collect())
}

impl Pictures {
    /// Puts those that the daemon has at the end of the attachments. The rest go on their own.
    pub(crate) fn join(
        self,
        attachments: &mut Vec<AgentAttachment>,
    ) -> Option<Vec<SendAgentMessageRequestImagesItem>> {
        match self {
            Self::Kept(files) => {
                let files = files.into_iter().map(Box::new);
                attachments.extend(files.map(AgentAttachment::UploadedFile));
                None
            }
            Self::Within(images) => Some(images).filter(|images| !images.is_empty()),
        }
    }
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.pictures.is_empty() && self.attachments.is_empty()
    }

    /// The request for this prompt. `id` is the client's name for it, by which the daemon tells of
    /// it later. Fails if the daemon is too old.
    pub fn message(
        self,
        agent: &str,
        id: &str,
        when: When,
        pictures: Pictures,
        server: Option<&ServerInfo>,
    ) -> Result<Message, Failure> {
        let can = |feature| server.is_some_and(|server| server.can(feature));
        let Self {
            text,
            mut attachments,
            switch,
            ..
        } = self;
        let images = pictures.join(&mut attachments);
        let attachments = Some(attachments);
        let Some(switch) = switch else {
            let behavior = match when {
                When::Now(ActiveTurnBehavior::Interrupt) => AgentActiveTurnBehavior::Interrupt,
                When::Now(ActiveTurnBehavior::Steer) => AgentActiveTurnBehavior::Steer,
                When::Later if !can("nonAgentMessageQueue") => {
                    return Err(outdated(
                        "Update the Paseo host to queue a message behind a running turn without an agent sender.",
                    ));
                }
                When::Later => AgentActiveTurnBehavior::Queue,
            };
            return Ok(Message::Prompt(SendAgentMessageRequest {
                r#type: SendAgentMessageRequestType::SendAgentMessageRequest,
                request_id: String::new(),
                agent_id: agent.into(),
                text,
                source_agent_id: None,
                source_agent_server_id: None,
                session_mode: None,
                message_id: Some(id.into()),
                active_turn_behavior: Some(behavior),
                images,
                attachments,
            }));
        };
        if !can("providerSwitching") {
            return Err(outdated(
                "Update the Paseo host to switch providers in an existing chat.",
            ));
        }
        if when == When::Later {
            require_queue(server)?;
        }
        Ok(Message::Switch(AgentProviderSwitchRequest {
            r#type: AgentProviderSwitchRequestType::AgentProviderSwitchRequest,
            request_id: String::new(),
            agent_id: agent.into(),
            provider: switch.provider,
            model: Some(switch.model),
            mode_id: Some(switch.mode),
            thinking_option_id: Some(switch.thinking),
            provider_options: switch.options.map(|options| options.into_iter().collect()),
            text,
            message_id: id.into(),
            images,
            attachments,
            // Now, the daemon always stops the turn for it.
            active_turn_behavior: (when == When::Later)
                .then_some(AgentProviderSwitchRequestActiveTurnBehavior::Queue),
        }))
    }

    /// Shows it at the end of the queue until the daemon does. The user sent something, so what
    /// waits there is not held back any more.
    pub fn waiting(&self, id: &str, now: Duration) -> Overlay<AgentQueue> {
        let pictures = self.pictures.iter().map(|picture| UploadedFileAttachment {
            r#type: UploadedFileAttachmentType::UploadedFile,
            id: picture.id.clone(),
            file_name: picture.name.clone().unwrap_or_else(|| "image".into()),
            mime_type: picture.mime.clone(),
            size: 0,
            path: String::new(),
            role: Some(UploadedFileAttachmentRole::Image),
        });
        let pictures = pictures.map(|picture| AgentAttachment::UploadedFile(Box::new(picture)));
        let attachments: Vec<_> = self.attachments.iter().cloned().chain(pictures).collect();
        let item = QueuedAgentMessagePayload {
            id: id.into(),
            seq: 0,
            enqueued_at: Time::from(now).to_string(),
            text: self.text.trim().into(),
            attachments: Some(attachments).filter(|all| !all.is_empty()),
            sender: QueuedMessageSender::User(Box::new(QueuedMessageSenderUser {
                kind: QueuedMessageSenderUserKind::User,
            })),
            held: false,
            state: QueuedAgentMessagePayloadState::Queued,
            provider_switch: self.switch.as_ref().map(|switch| QueuedProviderSwitch {
                provider: switch.provider.clone(),
                model: switch.model.clone().map(Some),
                mode_id: switch.mode.clone().map(Some),
                thinking_option_id: switch.thinking.clone().map(Some),
                provider_options: switch
                    .options
                    .clone()
                    .map(|options| options.into_iter().collect()),
            }),
        };
        let own = item.id.clone();
        let add = move |queue: Option<Collection<AgentQueue>>| {
            let queue = queue.unwrap_or_else(|| Collection::empty(held(false)));
            if queue.get(&item.id).is_some() {
                return Some(queue);
            }
            let last = queue.items().iter().map(|item| item.seq).max();
            let item = QueuedAgentMessagePayload {
                seq: last.unwrap_or(0).max(0) + 1,
                ..item.clone()
            };
            Some(queue.with(|items, about| {
                items.push(item);
                *about = held(false);
            }))
        };
        Overlay::new(add)
            .key(id)
            .settled(move |queue| queue.get(&own).is_some())
    }
}

/// Hides a prompt that the user took back from the queue.
pub fn withdrawn(id: &str) -> Overlay<AgentQueue> {
    let (own, gone) = (id.to_owned(), id.to_owned());
    Overlay::new(move |queue: Option<Collection<AgentQueue>>| {
        Some(queue?.with(|items, _| items.retain(|item| item.id != own)))
    })
    .settled(move |queue| queue.get(&gone).is_none())
}

/// Shows that a prompt leaves the queue. Until the daemon says so, the others stay held back if
/// they are now, so that the interface does not flicker.
pub fn promoted(id: &str, is_held: bool) -> Overlay<AgentQueue> {
    use QueuedAgentMessagePayloadState::Dispatching;

    let (own, sent) = (id.to_owned(), id.to_owned());
    Overlay::new(move |queue: Option<Collection<AgentQueue>>| {
        Some(queue?.with(|items, about| {
            for item in items.iter_mut().filter(|item| item.id == own) {
                item.state = Dispatching;
            }
            about.held |= is_held;
        }))
    })
    .settled(move |queue| {
        let item = queue.get(&sent);
        item.is_none_or(|item| item.state == Dispatching) || !queue.about().held
    })
}

/// Fails if the daemon has no queues.
pub fn require_queue(server: Option<&ServerInfo>) -> Result<(), Failure> {
    if server.is_some_and(|server| server.can("agentMessageQueue")) {
        return Ok(());
    }
    Err(outdated(
        "Update the host to view or manage an agent's message queue.",
    ))
}

fn held(held: bool) -> AgentQueueSyncResponseMessagePayloadSnapshotMeta {
    AgentQueueSyncResponseMessagePayloadSnapshotMeta { held }
}

fn outdated(why: &str) -> Failure {
    Failure::NotAsked(why.into())
}

/// As the daemon takes bytes in a message.
pub fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let at = |index: usize| u32::from(three.get(index).copied().unwrap_or(0));
        let all = at(0) << 16 | at(1) << 8 | at(2);
        for place in 0..4 {
            if place > three.len() {
                text.push('=');
            } else {
                let digit = all >> (18 - 6 * place) & 63;
                text.push(char::from(DIGITS[digit as usize]));
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_written_as_base64() {
        let written = ["", "f", "fo", "foo", "foob"].map(|text| base64(text.as_bytes()));
        assert_eq!(written, ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
        assert_eq!(base64(&[0, 1, 2, 3, 4, 5, 251, 255]), "AAECAwQF+/8=");
    }

    #[test]
    fn a_picture_without_a_name_gets_one() {
        let name = |name: Option<&str>, mime: &str| {
            let picture = Picture {
                id: "p1".into(),
                name: name.map(Into::into),
                mime: mime.into(),
                bytes: [1].into(),
            };
            file_of(&picture).unwrap().name
        };
        assert_eq!(name(Some(" cat.png "), "image/png"), "cat.png");
        assert_eq!(name(Some("  "), "image/JPEG"), "p1.jpg");
        assert_eq!(name(None, "image/tiff"), "p1.img");
    }
}
