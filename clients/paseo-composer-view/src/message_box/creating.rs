//! What is different where the message is for the first agent of a new workspace.

use gpui::{App, Context, Window};
use paseo_client::prompts::When;
use paseo_composer::Button;

use super::{BoxEvent, MessageBox, Purpose, Sending};

impl MessageBox {
    /// Whether nothing can be sent now.
    pub(super) fn is_blocked(&self, cx: &App) -> bool {
        let waits = match self.feed.purpose {
            Purpose::Send => false,
            // What the text has links to can still become what the workspace starts from.
            Purpose::Create => self.references.read(cx).is_busy(),
            Purpose::Launch(_) => false,
        };
        waits || self.feed.is_blocked || self.is_busy()
    }

    pub(super) fn create_button(&self, cx: &App) -> Button {
        if self.sending.is_some() {
            Button::Sending
        } else if self.is_blocked(cx) {
            Button::Nothing
        } else {
            Button::Send
        }
    }

    pub(super) fn submit(&mut self, when: When, window: &mut Window, cx: &mut Context<Self>) {
        match self.feed.purpose {
            Purpose::Send => self.send(when, window, cx),
            Purpose::Create | Purpose::Launch(_) => self.create(when, cx),
        }
    }

    fn create(&mut self, when: When, cx: &mut Context<Self>) {
        if self.is_blocked(cx) {
            return;
        }
        self.set_large(false, cx);
        let (text, items) = (self.text(cx).trim().to_owned(), self.items().to_vec());
        self.error = None;
        self.sending = Some(Sending {
            text: text.clone(),
            items: items.clone(),
            revision: self.revision,
            is_shown: true,
        });
        cx.emit(BoxEvent::Send { text, items, when });
        cx.notify();
    }

    /// The workspace is there, and the box goes on in it. What was written is in the chat now, and
    /// comes back if the agent does not start.
    pub fn hand_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.basket.replace(Vec::new());
        self.replace("", window, cx);
        if let Some(sending) = &mut self.sending {
            sending.is_shown = false;
            sending.revision = self.revision;
        }
    }
}
