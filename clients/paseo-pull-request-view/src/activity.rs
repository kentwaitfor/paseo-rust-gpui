//! What people wrote, each message, review or thread in its own box.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, MouseButton, Pixels, Role, Stateful, div, px};
use paseo_pull_request::{Entry, Message, MessageKind, Number, Thread, Verdict};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font;
use paseo_ui::icon::Icon;
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::project_tile::{identity, initial};
use paseo_ui::theme::{icon, radius};

use crate::checks::hovered;
use crate::names;
use crate::panel::{Panel, Subject};
use crate::parts::{Look, at_end};

/// The counts in the row over the messages.
pub(crate) fn counts(messages: &[Message], look: &Look) -> Vec<Div> {
    let count = |has: fn(&Message) -> bool| messages.iter().filter(|one| has(one)).count();
    let signals = &look.theme.colors.signals;
    let approved = count(|one| one.verdict() == Some(Verdict::Approved));
    let refused = count(|one| one.verdict() == Some(Verdict::ChangesRequested));
    let said = count(|one| {
        matches!(
            one.kind,
            MessageKind::Comment(_) | MessageKind::Review(Verdict::Commented)
        )
    });
    let (success, danger) = (signals.status_success, signals.status_danger);
    let muted = look.theme.colors.foreground_muted;
    [
        (approved, Icon::CircleCheck, icon::XS, success),
        (refused, Icon::CircleX, icon::XS, danger),
        (said, Icon::MessageSquare, px(11.), muted),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, icon, size, color)| look.count(look.icon(icon, size, color), count, color))
    .collect()
}

/// How many messages there are in what is folded.
fn hidden_count(count: usize, look: &Look) -> Div {
    let icon = look.muted_icon(Icon::MessageSquare, px(11.));
    look.count(icon, count, look.theme.colors.foreground_muted)
}

/// The first letter of the author, on the color that the author has everywhere.
fn avatar(message: &Message, size: Pixels, look: &Look) -> Div {
    div()
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::FULL)
        .bg(identity(&message.author.to_lowercase()))
        .children(initial(&message.author).map(|letter| {
            look.small(letter)
                .text_size(px(10.))
                .text_color(Color::WHITE)
        }))
}

fn verb(message: &Message, look: &Look) -> Div {
    let signals = &look.theme.colors.signals;
    let (icon, color) = match message.verdict() {
        Some(Verdict::Approved) => (Icon::CircleCheck, signals.status_success),
        Some(Verdict::ChangesRequested) => (Icon::CircleX, signals.status_danger),
        Some(Verdict::Commented) | None => return look.small(message.verb()).flex_none(),
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        .child(look.icon(icon, icon::XS, color))
        .child(look.small(message.verb()).text_color(color))
}

/// Who did what and when, and what else is at the end of the row.
fn who(row: Div, message: &Message, size: Pixels, end: Vec<AnyElement>, look: &Look) -> Div {
    row.flex()
        .items_center()
        .gap_2()
        .px_3()
        .child(avatar(message, size, look))
        .child(look.base(message.author.clone()))
        .child(verb(message, look))
        .child(
            at_end()
                .child(look.small(message.age.clone()))
                .children(end),
        )
}

fn badge(text: &'static str, colors: (Color, Color, Color), look: &Look) -> Div {
    let (color, background, border) = colors;
    div()
        .flex_none()
        .px_2()
        .py(px(3.))
        .rounded(radius::FULL)
        .border_1()
        .border_color(border)
        .bg(background)
        .child(look.small(text).text_color(color))
}

impl Panel {
    pub(crate) fn draw_entry(
        &self,
        request: Number,
        entry: &Entry,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let is_folded = self.folds.is_folded(request, entry);
        let colors = &look.theme.colors;
        let id = entry.id();
        let card = div()
            .named(names::card(id))
            .group(names::card(id).as_str().to_owned())
            .mx_3()
            .mb_3()
            .border_1()
            .border_color(colors.border)
            .rounded(radius::LG)
            .overflow_hidden();
        match entry {
            Entry::Thread(thread) => card.child(self.draw_thread(request, thread, look, cx)),
            Entry::Single(message) if !message.has_body() => {
                let end = vec![self.draw_actions(id, message, look, cx)];
                let header = who(div(), message, px(20.), end, look);
                let press = self.opens(&message.url, cx);
                let name = names::card(id);
                let row = div().named(name.clone()).group(name.as_str().to_owned());
                row.mx_3().mb_2().child(
                    self.header(id, message.author.clone(), header, look)
                        .on_click(press),
                )
            }
            Entry::Single(message) => {
                let end = vec![self.draw_actions(id, message, look, cx)];
                let header = who(div(), message, px(20.), end, look);
                card.child(
                    self.header(id, message.author.clone(), header, look)
                        .aria(is_folded)
                        .on_click(self.folds(request, id, is_folded, cx)),
                )
                .when(!is_folded, |card| {
                    card.children(self.draw_text(message, cx))
                        .children(self.draw_add(id, message, look, cx))
                })
            }
            Entry::Review { review, threads } => {
                let add = (is_folded && self.told.takes_chat && review.is_for_chat())
                    .then(|| self.draw_add_button(id, review, look, cx));
                let count = is_folded.then(|| hidden_count(threads.len(), look));
                let mut end: Vec<_> = add.into_iter().collect();
                end.extend(count.map(IntoElement::into_any_element));
                end.push(self.draw_actions(id, review, look, cx));
                let header = who(div(), review, px(20.), end, look);
                let nested = threads.iter().map(|thread| {
                    div()
                        .mx_3()
                        .mb_2()
                        .border_1()
                        .border_color(colors.border)
                        .rounded(radius::MD)
                        .overflow_hidden()
                        .child(self.draw_thread(request, thread, look, cx))
                });
                card.child(
                    self.header(id, review.author.clone(), header, look)
                        .aria(is_folded)
                        .on_click(self.folds(request, id, is_folded, cx)),
                )
                .when(!is_folded, |card| {
                    card.children(self.draw_text(review, cx))
                        .children(self.draw_add(id, review, look, cx))
                        .when(!threads.is_empty(), |card| {
                            card.child(div().py_1().children(nested))
                        })
                })
            }
        }
        .into_any_element()
    }

    fn header(&self, id: &str, label: String, row: Div, look: &Look) -> Header {
        let name = names::header(id);
        let row = row
            .min_h(px(36.))
            .py_2()
            .hover(hovered(look.theme))
            .named(name.clone())
            .role(Role::Button)
            .aria_label(label);
        Header { name, row }
    }

    fn folds(
        &self,
        request: Number,
        id: &str,
        is_folded: bool,
        cx: &Context<Self>,
    ) -> paseo_ui::control::Press {
        let id = id.to_owned();
        Box::new(cx.listener(move |panel, _, _, cx| {
            panel.folds.set(request, &id, !is_folded);
            cx.notify();
        }))
    }

    fn draw_text(&self, message: &Message, cx: &Context<Self>) -> Option<Div> {
        let text = self.texts_of(message, cx)?;
        Some(div().px_3().pt_2().pb_3().child(text))
    }

    fn draw_add_button(
        &self,
        id: &str,
        message: &Message,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let press = self.adds(Subject::Message(message.clone()), cx);
        look.chat_button(names::for_chat(id))
            .on_click(press)
            .into_any_element()
    }

    /// The row below a message, for an agent.
    fn draw_add(
        &self,
        id: &str,
        message: &Message,
        look: &Look,
        cx: &Context<Self>,
    ) -> Option<Div> {
        (self.told.takes_chat && message.is_for_chat())
            .then(|| foot(self.draw_add_button(id, message, look, cx)))
    }

    /// The button of a menu. It can be seen while the mouse is over the message.
    fn draw_menu(
        &self,
        id: &str,
        group: String,
        subject: Subject,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let is_open = self.menu_is_open(&subject, cx);
        let shows = is_open || Pointer::of(cx).is_finger();
        let colors = &look.theme.colors;
        let (highlight, bright) = (colors.interaction_highlight, colors.foreground);
        let name = names::actions(id);
        let label = match subject {
            Subject::Message(_) => "Comment actions",
            Subject::Thread(_) => "Thread actions",
        };
        let menu = self.menu_of(&subject);
        let button = div()
            .group(name.as_str().to_owned())
            .named(name.clone())
            .role(Role::Button)
            .aria_label(label)
            .flex_none()
            .p(px(2.))
            .rounded(radius::BASE)
            .hover(move |button| button.bg(highlight))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                look.muted_icon(Icon::Ellipsis, icon::SM)
                    .group_hover(name.as_str().to_owned(), move |icon| {
                        icon.text_color(bright)
                    }),
            );
        let press = cx.listener(move |panel, _, window, cx| {
            cx.stop_propagation();
            panel.open_menu(subject.clone(), window, cx);
        });
        let button = Control::new(name, button, Ring::Missing).on_click(Box::new(press));
        div()
            .relative()
            .w(px(22.))
            .flex_none()
            .flex()
            .justify_center()
            .when(!shows, |slot| {
                slot.opacity(0.).group_hover(group, |slot| slot.opacity(1.))
            })
            .child(div().relative().child(button).children(menu))
            .into_any_element()
    }

    fn draw_actions(
        &self,
        id: &str,
        message: &Message,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let group = names::card(id).as_str().to_owned();
        self.draw_menu(id, group, Subject::Message(message.clone()), look, cx)
    }

    fn draw_thread(
        &self,
        request: Number,
        thread: &Thread,
        look: &Look,
        cx: &Context<Self>,
    ) -> Div {
        let is_folded = self.folds.is_thread_folded(request, thread);
        let colors = &look.theme.colors;
        let id = &thread.id;
        let group = format!("in-{id}");
        let title = thread.place().map(|place| place.label());
        let title = title.unwrap_or_else(|| "Discussion thread".into());
        let resolved = (thread.is_resolved() == Some(true)).then(|| {
            let signals = &colors.signals;
            let tint = signals.status_success_tint;
            badge(
                "Resolved",
                (signals.status_success, tint, Color::TRANSPARENT),
                look,
            )
        });
        let outdated = thread.is_outdated().then(|| {
            let look_of = (colors.foreground_muted, colors.surface3, colors.border);
            badge("Outdated", look_of, look)
        });
        let count = is_folded.then(|| hidden_count(1 + thread.replies.len(), look));
        let subject = Subject::Thread(thread.clone());
        let end = at_end().children(count).child(self.draw_menu(
            id,
            group.clone(),
            subject.clone(),
            look,
            cx,
        ));
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .bg(colors.surface1)
            .child(
                look.small(title.clone())
                    // Paseo means it to be that of code, but its web page and its desktop app forget it.
                    .when(cfg!(target_os = "ios"), |path| {
                        path.font_family(font::code(cx))
                    })
                    .text_color(colors.foreground),
            )
            .children(resolved)
            .children(outdated)
            .child(end);
        let header = self
            .header(id, title, header, look)
            .aria(is_folded)
            .on_click(self.folds(request, id, is_folded, cx));
        let block = div().group(group).child(header);
        if is_folded {
            return block;
        }
        let replies = thread.replies.iter().map(|reply| {
            div()
                .border_1()
                .border_color(colors.border)
                .rounded(radius::MD)
                .bg(colors.surface1)
                .mb_2()
                .overflow_hidden()
                .child(self.draw_comment(reply, look, cx))
        });
        let root = self.draw_comment(&thread.root, look, cx);
        block
            .child(root.border_t_1().border_color(colors.border))
            .when(!thread.replies.is_empty(), |block| {
                block.child(div().mx_3().mt_2().children(replies))
            })
            .when(self.told.takes_chat, |block| {
                let button = look.chat_button(names::for_chat(id));
                block.child(foot(
                    button.on_click(self.adds(subject, cx)).into_any_element(),
                ))
            })
    }

    /// One message of a thread.
    fn draw_comment(&self, message: &Message, look: &Look, cx: &Context<Self>) -> Div {
        let id = &message.id;
        let end = vec![self.draw_actions(id, message, look, cx)];
        let header = div().min_h_8().pt_2().pb_1();
        let text = self.texts_of(message, cx);
        div()
            .group(names::card(id).as_str().to_owned())
            .pb_2()
            .child(who(header, message, px(16.), end, look))
            .children(text.map(|text| div().px_3().pt_2().child(text)))
    }
}

fn foot(button: AnyElement) -> Div {
    div().flex().pr_2().pb_2().child(button)
}

/// The first line of a box, which opens and closes it.
struct Header {
    name: paseo_ui::names::Name,
    row: Stateful<Div>,
}

impl Header {
    fn aria(mut self, is_folded: bool) -> Self {
        self.row = self.row.aria_expanded(!is_folded);
        self
    }

    fn on_click(self, press: paseo_ui::control::Press) -> Control {
        Control::new(self.name, self.row, Ring::Missing).on_click(press)
    }
}
