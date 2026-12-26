//! Going back to an earlier message. What the user wrote there comes back into the box.

use std::future::Future;

use gpui::{Context, Window};
use paseo_attachments::Item;
use paseo_client::chat::{Image, Picture, Prompt};
use paseo_client::files::{Read, ReadFile};
use paseo_protocol::{AgentAttachment, AgentRewindMode, UploadedImage};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::AgentKey;

use crate::daemon::Daemon;
use crate::screens::Screens;

const MISSING: &str = "Some images could not be restored.";
const FAILED: &str = "Failed to rewind agent";

/// The picture itself, so that it can be sent again.
fn read(daemon: &dyn Daemon, image: Image) -> impl Future<Output = Option<Picture>> + use<> {
    let (own, there) = match image {
        Image::Own(own) => (Some(own), None),
        Image::Uploaded(there) => (None, Some(there)),
    };
    let there = there.and_then(|there| {
        let wanted = ReadFile::named(&there.path, None)?;
        Some((daemon.read_file(wanted), there))
    });
    async move {
        let Some((read, there)) = there else {
            return own;
        };
        let Ok(Read::File(file)) = read.await else {
            return None;
        };
        let UploadedImage {
            id,
            file_name,
            mime_type,
            ..
        } = there;
        Some(Picture {
            id,
            name: Some(file_name),
            mime: if mime_type.is_empty() {
                file.about.mime
            } else {
                mime_type
            },
            bytes: file.bytes,
        })
    }
}

fn item(attachment: AgentAttachment) -> Item {
    match attachment {
        AgentAttachment::UploadedFile(file) => Item::File(*file),
        other => Item::Returned(other),
    }
}

impl Screens {
    pub(crate) fn rewind(
        &mut self,
        agent: &AgentKey,
        message: &str,
        mode: AgentRewindMode,
        prompt: &Prompt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(daemon) = self.hosts.daemon(agent.host()).cloned() else {
            return;
        };
        if !self.rewinding.insert(agent.clone()) {
            return;
        }
        self.refresh_box(agent, window, cx);
        // With the files alone, the message stays in the chat.
        let back = (mode != AgentRewindMode::Files).then(|| prompt.clone());

        let (agent, message) = (agent.clone(), message.to_owned());
        cx.spawn_in(window, async move |screens, cx| {
            // The daemon may not have them any more once it went back.
            let mut pictures = vec![];
            let images = back.iter().flat_map(|prompt| prompt.images.clone());
            for read in images
                .map(|image| read(&*daemon, image))
                .collect::<Vec<_>>()
            {
                pictures.push(read.await);
            }
            let result = daemon.rewind(agent.id(), &message, mode).await;
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.rewinding.remove(&agent);
                screens.refresh_box(&agent, window, cx);
                if let Some(chat) = screens.chats.get(&agent).cloned() {
                    chat.update(cx, |chat, cx| chat.rewound(window, cx));
                }
                match (result, back) {
                    (Ok(()), Some(prompt)) => {
                        screens.put_back(&agent, prompt, pictures, window, cx);
                    }
                    (Ok(()), None) => {}
                    (Err(why), _) => {
                        let why = why.to_string();
                        let why = if why.is_empty() { FAILED.into() } else { why };
                        toast::show(Toast::error(why), cx);
                    }
                }
            });
        })
        .detach();
    }

    fn put_back(
        &mut self,
        agent: &AgentKey,
        prompt: Prompt,
        pictures: Vec<Option<Picture>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_missing = pictures.iter().any(Option::is_none);
        let pictures = pictures.into_iter().flatten().map(Item::Picture);
        let others = prompt.attachments.into_iter().map(item);
        let items = pictures.chain(others).collect();
        let mut with = self.user_tabs().into_values();
        let is_shown = with.any(|tab| tab.agent().as_ref() == Some(agent));
        if let Some(own) = self.boxes.of(agent).cloned() {
            own.update(cx, |own, cx| {
                let is_back = own.put_back_if_empty(&prompt.text, items, window, cx);
                if is_back && is_shown && !prompt.text.is_empty() {
                    own.focus(window, cx);
                }
            });
        }
        self.go_to_end(agent, cx);
        if is_missing {
            toast::show(Toast::new(MISSING), cx);
        }
    }
}
