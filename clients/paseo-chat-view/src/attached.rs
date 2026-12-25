//! The pictures and files that went with a message of the user.

use gpui::prelude::*;
use gpui::{App, Entity, Pixels, Window, div, px};
use paseo_attachments::{Entry, sent};
use paseo_attachments_view::{Album, Line, LineEvent, Room};
use paseo_client::chat::Prompt;
use paseo_ui::popover::Opens;

use crate::view::{ChatEvent, ChatView};

/// A line with them, whatever there is.
const HEIGHT: Pixels = px(28.);
/// Above the text.
const GAP: Pixels = px(8.);

#[derive(IntoElement)]
pub(crate) struct Attached {
    pub(crate) message: String,
    pub(crate) entries: Vec<Entry>,
    pub(crate) has_text: bool,
    /// The most that the line takes.
    pub(crate) room: Pixels,
    pub(crate) album: Entity<Album>,
    pub(crate) view: Entity<ChatView>,
}

pub(crate) fn entries(prompt: &Prompt) -> Vec<Entry> {
    sent(&prompt.images, &prompt.attachments)
}

/// What they take of the height of a message.
pub(crate) fn height(has_any: bool, has_text: bool) -> Pixels {
    match (has_any, has_text) {
        (false, _) => px(0.),
        (true, false) => HEIGHT,
        (true, true) => HEIGHT + GAP,
    }
}

impl RenderOnce for Attached {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let room = Room::UpTo(self.room);
        let (message, album, view) = (self.message.clone(), self.album, self.view);
        let line = window.use_keyed_state(self.message, cx, move |_, cx| {
            let line = Line::new(message, room, Opens::Below, album, cx);
            let own = cx.entity();
            view.update(cx, |_, cx| {
                cx.subscribe(&own, |_, _, event, cx| match event {
                    LineEvent::View(picture) => cx.emit(ChatEvent::Enlarge(picture.clone())),
                    // Nothing of a message that was sent can be opened or removed.
                    LineEvent::Open(_) | LineEvent::Remove(_) => {}
                })
                .detach();
            });
            line
        });
        line.update(cx, |line, cx| {
            line.set_room(room, cx);
            line.show(self.entries, window, cx);
        });
        div()
            .flex()
            .when(self.has_text, |row| row.mb(GAP))
            .child(line)
    }
}
