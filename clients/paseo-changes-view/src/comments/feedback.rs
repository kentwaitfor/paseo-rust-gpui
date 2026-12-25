//! The button that sends the comments to an agent, over the end of the page.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Pixels, Role, Window, div, px};
use paseo_review::{Circumstances, Sending};
use paseo_ui::button::{FLOATING, floating_text_button};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Viewport;
use paseo_ui::menu::Item;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::text_button::{self, Look, TextButton};
use paseo_ui::theme::{ActiveTheme, radius};

use super::{Comments, CommentsEvent};
use crate::names;

const EDGE: Pixels = px(16.);
/// Below a button on a phone.
const GAP: Pixels = px(12.);
/// Between a notice and the bottom on a phone.
const NOTICE_ON_PHONES: Pixels = px(88.);
/// What the page leaves free above the button, for the notice.
const FOR_NOTICE: Pixels = px(44.);

impl Comments {
    pub(super) fn send(&mut self, agent: &str, cx: &mut Context<Self>) {
        let Some(sending) = self.sending(cx).filter(|sending| sending.can_send) else {
            return;
        };
        let to = self.recipients.iter().find(|to| to.agent == agent).cloned();
        let attached = self.attached.clone().filter(|_| sending.can_send);
        if let (Some(to), Some(attached)) = (to, attached) {
            let feedback = self.reviews.update(cx, |reviews, cx| {
                reviews.send(attached.key, to, attached.attachment, cx)
            });
            cx.emit(CommentsEvent::Send(feedback));
        }
    }

    fn sending(&self, cx: &Context<Self>) -> Option<Sending> {
        let key = &self.subject.as_ref()?.key;
        let reviews = self.reviews.read(cx);
        let sendable = self.attached.as_ref();
        let now = Circumstances {
            comments: reviews.comments(key).len(),
            sendable: sendable.map_or(0, |attached| attached.attachment.comments.len()),
            agents: self.recipients.len(),
            is_offline: self.is_offline,
        };
        Sending::new(&reviews.phase(key), now)
    }

    /// How much of the end of the page the button covers.
    pub fn covered(&self, is_compact: bool, window: &Window, cx: &Context<Self>) -> Pixels {
        match self.sending(cx) {
            Some(sending) if sending.has_button => {
                let button = if is_compact {
                    FLOATING + GAP
                } else {
                    text_button::height(sizing(window, cx)) + EDGE
                };
                button + FOR_NOTICE
            }
            _ => px(0.),
        }
    }

    fn press(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let [only] = self.recipients.as_slice() {
            let agent = only.agent.clone();
            self.send(&agent, cx);
        } else {
            self.menu.update(cx, |menu, cx| menu.open(window, cx));
        }
    }

    fn button(
        &self,
        sending: &Sending,
        is_compact: bool,
        below: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let press = Box::new(cx.listener(|own, _, window, cx| own.press(window, cx)));
        let label = sending.label.clone();
        let place = div().absolute();
        if is_compact {
            let button =
                floating_text_button(names::FEEDBACK, label, Icon::Send, window, cx.theme())
                    .disabled(!sending.can_send)
                    .on_click(press);
            let place = place.right(EDGE).bottom(below + GAP);
            return place
                .child(button)
                .child(self.menu.clone())
                .into_any_element();
        }
        let button = TextButton::new(names::FEEDBACK, label, Look::Main)
            .icon(Icon::Send)
            .disabled(!sending.can_send)
            .draw(sizing(window, cx), window, cx)
            .on_click(press);
        place
            .w_full()
            .bottom(below + EDGE)
            .flex()
            .justify_center()
            .child(
                div()
                    .relative()
                    .occlude()
                    .child(button)
                    .child(self.menu.clone()),
            )
            .into_any_element()
    }
}

impl Render for Comments {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sending = self
            .sending(cx)
            .filter(|_| self.shows != super::Shows::Tree);
        let agents = self.recipients.iter().map(|to| {
            let name = Name::of(names::FEEDBACK_MENU.as_str(), &to.agent);
            Item::new(name, to.label.clone(), to.agent.clone())
                .icon(to.icon)
                .into()
        });
        let agents = agents.collect();
        self.menu.update(cx, |menu, cx| menu.show(agents, cx));
        let area = window.viewport_size();
        let is_compact = Viewport::new(area.width.into(), area.height.into()).is_compact();
        let below = self.below + window.insets().safe_area.bottom;
        let button = sending.as_ref().filter(|sending| sending.has_button);
        let button = button.map(|sending| self.button(sending, is_compact, below, window, cx));
        let theme = cx.theme();
        let notice = sending.and_then(|sending| Some((sending.notice?, sending.has_failed)));
        let notice = notice.map(|(notice, has_failed)| {
            let size = theme.font_sizes.sm;
            let color = if has_failed {
                theme.colors.destructive
            } else {
                theme.colors.foreground
            };
            let bottom = if is_compact {
                NOTICE_ON_PHONES
            } else {
                text_button::height(sizing(window, cx)) + EDGE + px(8.)
            };
            let row = div()
                .named(names::FEEDBACK_NOTICE)
                .role(Role::Alert)
                .aria_label(notice.clone())
                .occlude()
                .absolute()
                .left(EDGE)
                .right(EDGE)
                .bottom(below + bottom)
                .flex();
            let row = if is_compact {
                row.justify_end()
            } else {
                row.justify_center()
            };
            row.child(
                div()
                    .p_2()
                    .rounded(radius::MD)
                    .bg(theme.colors.surface1)
                    .text_size(size)
                    .line_height(line_height(size, window))
                    .text_color(color)
                    .child(notice),
            )
        });
        // It is as large as the page, but nothing of it is where nothing is drawn.
        div()
            .absolute()
            .inset_0()
            .children(button)
            .children(notice)
            .child(self.sheet.clone())
    }
}
