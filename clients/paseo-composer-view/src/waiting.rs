//! The messages that wait for the agent, above the box.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Pixels, Role, SharedString, Window, div, px};
use paseo_composer::{Cause, Queue, Waiting};
use paseo_ui::button::{Place, icon_button};
use paseo_ui::control::{Control, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::message_box::BoxEvent;
use crate::names;
use crate::sizes::Sizes;

/// Some rows and the start of the next one, so that people see that there are more.
const HIGHEST: Pixels = px(240.);
/// On a phone, two rows leave enough room for the chat.
const HIGHEST_COMPACT: Pixels = px(140.);

/// Tells the owner of the box.
pub(crate) type Tell = Rc<dyn Fn(BoxEvent, &mut App)>;

/// `None` if there is nothing to say.
pub(crate) fn draw(
    queue: &Queue,
    is_compact: bool,
    sizes: Sizes,
    tell: &Tell,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    if queue.waiting.is_empty() && !queue.has_failed {
        return None;
    }
    let highest = if is_compact { HIGHEST_COMPACT } else { HIGHEST };
    let rows = queue.waiting.iter().map(|waiting| {
        let row = row(waiting, sizes, tell, window, cx);
        row.named(names::waiting(&waiting.id)).role(Role::ListItem)
    });
    let rows = div()
        .named(names::QUEUE)
        .role(Role::List)
        .aria_label("Queued messages")
        .min_h_0()
        .max_h(highest)
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_2()
        .children(rows);
    let mut track = div().min_h_0().flex().flex_col().gap_2();
    // When there is too little room, it goes from here first, and only then from the box.
    track.style().flex_shrink = Some(1000.);
    let track = track
        .when(queue.has_failed, |track| {
            track.child(
                status(sizes, window, cx)
                    .child("Couldn't load the queue")
                    .child(retry(sizes.sizing, tell, cx)),
            )
        })
        .when(queue.is_paused, |track| {
            let icon = Icon::Pause.draw(icon::XS, Sizing::Pointer);
            track.child(
                status(sizes, window, cx)
                    .child(icon.text_color(cx.theme().colors.foreground_muted))
                    .child("Queue paused until you send a message"),
            )
        });
    Some(track.child(rows).into_any_element())
}

/// A line whose text starts where the text in the box does.
fn status(sizes: Sizes, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.sm;
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .pl(sizes.side + px(1.))
        .pr(sizes.side)
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground_muted)
}

fn retry(sizing: Sizing, tell: &Tell, cx: &App) -> Control {
    let color = cx.theme().colors.foreground;
    let height = match sizing {
        Sizing::Pointer => px(28.),
        Sizing::Touch => px(32.),
    };
    let button = div()
        .named(names::QUEUE_RETRY)
        .role(Role::Button)
        .aria_label("Retry")
        .h(height)
        .px(px(13.))
        .flex()
        .items_center()
        .rounded(radius::FULL)
        .font_weight(gpui::FontWeight::MEDIUM)
        .hover(move |style| style.text_color(color))
        .active(|style| style.opacity(0.85))
        .child("Retry");
    let tell = tell.clone();
    Control::new(names::QUEUE_RETRY, button, Ring::Around(radius::FULL))
        .on_click(Box::new(move |_, _, cx| tell(BoxEvent::RetryQueue, cx)))
}

fn row(waiting: &Waiting, sizes: Sizes, tell: &Tell, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let muted = theme.colors.foreground_muted;
    let meta = |icon: Icon, text: &str| {
        let size = theme.font_sizes.sm;
        div()
            .flex()
            .items_center()
            .gap_1()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(muted)
            .child(icon.draw(icon::XS, Sizing::Pointer).text_color(muted))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(text.to_owned())),
            )
    };
    let base = theme.font_sizes.base;
    let sender = waiting.sender.as_ref().map(|(cause, label)| {
        let icon = match cause {
            Cause::Agent => Icon::Bot,
            Cause::ChangeRequest => Icon::GitPullRequest,
        };
        meta(icon, label)
    });
    let text = (!waiting.text.is_empty()).then(|| {
        div()
            .text_size(base)
            .line_height(line_height(base, window))
            .text_color(theme.colors.foreground)
            .line_clamp(2)
            .text_ellipsis()
            .child(SharedString::from(waiting.text.clone()))
    });
    let attachments = waiting.attachments.as_ref();
    let switch = waiting.switch.as_ref();
    let body = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .children(sender)
        .children(text)
        .children(attachments.map(|text| meta(Icon::Paperclip, text)))
        .children(switch.map(|text| meta(Icon::ArrowRightLeft, text)));

    let button = |(name, label): (Name, &'static str), icon: Icon, event: BoxEvent| {
        let tell = tell.clone();
        icon_button((name, label), icon, muted, Place::Row, sizes.sizing, theme)
            .tooltip(Tooltip::new(label, Side::Top))
            .disabled(waiting.is_busy)
            .on_click(Box::new(move |_, _, cx| tell(event.clone(), cx)))
    };
    let id = || waiting.id.clone();
    let edit = waiting.can_edit.then(|| {
        let named = (names::edit(&waiting.id), "Edit queued message");
        button(named, Icon::Pencil, BoxEvent::Edit(id()))
    });
    let send = (names::send_now(&waiting.id), "Send queued message now");
    let cancel = (names::cancel(&waiting.id), "Cancel queued message");
    let actions = div()
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        .children(edit)
        .child(button(send, Icon::ArrowUp, BoxEvent::SendNow(id())))
        .child(button(cancel, Icon::X, BoxEvent::Cancel(id())));
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .pl(sizes.side)
        .pr_2()
        .py_2()
        .rounded(radius::LG)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.surface1)
        .child(body)
        .child(actions)
}
