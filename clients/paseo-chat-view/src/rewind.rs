//! Going back to before a message, with the menu that offers it.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, Role, Stateful, Subscription, Window, div, px};
use paseo_chat::Item as ChatItem;
use paseo_client::chat::{Content, Coverage, Prompt, Row};
use paseo_protocol::{AgentRewindMode as Mode, AgentSnapshotPayloadCapabilities};
use paseo_ui::control::{Control, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon};

use crate::names;
use crate::view::{ChatEvent, ChatView};

const LABEL: &str = "Rewind to this message";
const WARNING: &str = "This action cannot be undone";
const DELAY: std::time::Duration = std::time::Duration::from_millis(250);

/// What an agent can go back with.
pub fn rewinds(can: &AgentSnapshotPayloadCapabilities) -> Rc<[Mode]> {
    let all = [
        (Mode::Conversation, can.supports_rewind_conversation),
        (Mode::Files, can.supports_rewind_files),
        (Mode::Both, can.supports_rewind_both),
    ];
    let own = all.into_iter().filter(|(_, can)| *can == Some(true));
    own.map(|(mode, _)| mode).collect()
}

/// The prompt that a row shows, and its ID, if the agent can go back to before it.
fn target<'a>(row: &'a Row, coverage: Option<&Coverage>) -> Option<(&'a str, &'a Prompt)> {
    let Content::Prompt(prompt) = &row.content else {
        return None;
    };
    let message = prompt.message_id.as_deref().filter(|id| !id.is_empty())?;
    let has_any = !prompt.text.trim().is_empty()
        || !prompt.images.is_empty()
        || !prompt.attachments.is_empty();
    // Another provider had what was before that.
    let segment = coverage.and_then(|own| own.segment).filter(|at| *at > 0);
    let is_own = match (segment, &row.position) {
        (Some(segment), Some(position)) => position.start > segment,
        _ => true,
    };
    (has_any && is_own).then_some((message, prompt))
}

/// The menu, which belongs to one message at a time.
pub(crate) struct Rewind {
    menu: Entity<Menu<Mode>>,
    /// The row with the message that it was opened for.
    row: Option<String>,
    /// What the daemon is asked for.
    pending: Option<Mode>,
    _heard: [Subscription; 2],
}

impl Rewind {
    pub(crate) fn new(cx: &mut Context<ChatView>) -> Self {
        let menu =
            cx.new(|cx| Menu::new(names::REWIND_MENU, Opens::BelowAtEnd, cx).least_width(px(220.)));
        Self {
            _heard: [
                cx.observe(&menu, |_, _, cx| cx.notify()),
                cx.subscribe(&menu, |view, _, event, cx| {
                    if let MenuEvent::Chosen(mode) = event {
                        view.rewind(*mode, cx);
                    }
                }),
            ],
            menu,
            row: None,
            pending: None,
        }
    }

    fn show(&self, modes: &[Mode], cx: &mut App) {
        let items = modes.iter().map(|mode| self.item(*mode).into());
        let above = [Entry::Hint(WARNING.into(), None), Entry::Separator];
        let entries = above.into_iter().chain(items).collect();
        self.menu.update(cx, |menu, cx| {
            menu.hold(self.pending.is_some());
            menu.show(entries, cx);
        });
    }

    fn item(&self, mode: Mode) -> Item<Mode> {
        let (name, label, icon) = match mode {
            Mode::Conversation => (
                names::REWIND_CONVERSATION,
                "Rewind conversation",
                Icon::MessageSquare,
            ),
            Mode::Files => (names::REWIND_FILES, "Rewind files", Icon::FileText),
            Mode::Both => (
                names::REWIND_BOTH,
                "Rewind conversation and files",
                Icon::Layers,
            ),
        };
        let item = Item::new(name, label, mode).icon(icon).bright_icon();
        let item = item.stays_open();
        match self.pending {
            Some(pending) if pending == mode => item.pending(label),
            pending => item.disabled(pending.is_some()),
        }
    }
}

impl ChatView {
    /// The button of a message, if the agent can go back to before it.
    pub(crate) fn rewind_button(
        &self,
        item: &ChatItem,
        view: &Entity<Self>,
        cx: &App,
    ) -> Option<Control> {
        let ChatItem::Row(row) = item else {
            return None;
        };
        target(row, self.feed.open.chat.coverage.as_ref())?;
        if self.feed.rewinds.is_empty() {
            return None;
        }
        let own = &self.rewind;
        let is_open = self.offers_rewind(&row.id, cx);
        let menu = is_open.then(|| own.menu.clone());
        let name = names::rewind(&row.id);
        let button = draw(name.clone(), is_open, cx).children(menu);
        let tooltip = Tooltip {
            delay: DELAY,
            ..Tooltip::new(LABEL, Side::Top).small()
        };
        let (view, row) = (view.clone(), row.id.clone());
        let button = Control::new(name, button, Ring::Around(px(0.)))
            .tooltip(tooltip)
            .disabled(own.pending.is_some())
            .on_click(Box::new(move |_, window, cx| {
                view.update(cx, |view, cx| view.offer_rewind(&row, window, cx));
            }));
        Some(button)
    }

    /// Whether the menu is open for this row.
    pub(crate) fn offers_rewind(&self, row: &str, cx: &App) -> bool {
        self.rewind.row.as_deref() == Some(row) && self.rewind.menu.read(cx).is_open()
    }

    fn offer_rewind(&mut self, row: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.rewind.row = Some(row.to_owned());
        self.rewind.show(&self.feed.rewinds, cx);
        let menu = self.rewind.menu.clone();
        menu.update(cx, |menu, cx| menu.toggle(window, cx));
        cx.notify();
    }

    fn rewind(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.rewind.pending.is_some() {
            return;
        }
        let Some(id) = self.rewind.row.as_deref() else {
            return;
        };
        let row = self.rows().iter().find_map(|placed| match &placed.item {
            ChatItem::Row(row) if row.id == id => Some(row),
            _ => None,
        });
        let coverage = self.feed.open.chat.coverage.as_ref();
        let Some((message, prompt)) = row.and_then(|row| target(row, coverage)) else {
            return;
        };
        cx.emit(ChatEvent::Rewind {
            message: message.to_owned(),
            mode,
            prompt: Box::new(prompt.clone()),
        });
        self.rewind.pending = Some(mode);
        self.rewind.show(&self.feed.rewinds, cx);
        cx.notify();
    }

    /// The daemon went back, or it could not.
    pub fn rewound(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rewind.pending = None;
        self.rewind.show(&self.feed.rewinds, cx);
        let menu = self.rewind.menu.clone();
        menu.update(cx, |menu, cx| menu.close(window, cx));
        cx.notify();
    }
}

fn draw(name: Name, is_open: bool, cx: &App) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    let near = colors.foreground;
    let color = if is_open {
        near
    } else {
        colors.foreground_muted
    };
    let group = name.as_str().to_owned();
    let drawing = Icon::Undo2
        .draw(icon::MD, Sizing::Pointer)
        .text_color(color)
        .group_hover(group.clone(), move |style| style.text_color(near));
    div()
        .named(name)
        .group(group)
        .role(Role::Button)
        .aria_label(LABEL)
        .flex_none()
        .p_1()
        .child(drawing)
}

#[cfg(test)]
mod tests {
    use paseo_client::chat::{Position, Time};

    use super::*;

    fn row(start: i64, message: Option<&str>, text: &str) -> Row {
        let prompt = Prompt {
            text: text.into(),
            message_id: message.map(Into::into),
            ..Prompt::default()
        };
        Row {
            id: "row".into(),
            position: Some(Position {
                epoch: "epoch".into(),
                start,
                seq: start,
            }),
            turn: None,
            time: Time(0),
            metrics: vec![],
            content: Content::Prompt(prompt),
        }
    }

    #[test]
    fn only_messages_that_the_provider_knows_can_be_gone_back_to() {
        let coverage = |segment| Coverage {
            epoch: "epoch".into(),
            start: 1,
            end: 9,
            segment,
            islands: vec![],
        };
        let can = |row: &Row, segment| target(row, Some(&coverage(segment))).is_some();
        let own = row(5, Some("m"), "Text");
        assert!(can(&own, None) && can(&own, Some(0)) && can(&own, Some(4)));
        assert!(!can(&own, Some(5)));
        assert!(!can(&row(5, None, "Text"), None));
        assert!(!can(&row(5, Some("m"), " "), None));
    }
}
