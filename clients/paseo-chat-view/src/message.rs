//! What people and agents wrote.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Role, Stateful, Window, div, linear_color_stop, linear_gradient, px};
use paseo_chat::{Placed, capped};
use paseo_content::markdown::prepare::Growth;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::{ActiveTheme, radius};

use crate::attached::{self, Attached};
use crate::copy::CopyButton;
use crate::footer::DETAILS;
use crate::names;
use crate::row::is_compact;
use crate::texts::{Letters, Shelf};

/// A long prompt shows only so much at first.
const PREVIEW: Pixels = px(240.);
const FADE: Pixels = px(48.);
const PADDING: Pixels = px(16.);
/// Above the button that shows less.
const OPEN_GAP: Pixels = px(8.);

pub(crate) struct Prompt<'a> {
    pub(crate) id: &'a str,
    pub(crate) text: &'a str,
    /// The same as it is shown.
    pub(crate) letters: Letters,
    pub(crate) attached: Option<Attached>,
    /// Who wrote it, if that was another agent.
    pub(crate) sender: Option<Control>,
    /// When it was sent, in words.
    pub(crate) when: String,
    /// The daemon does not have it yet.
    pub(crate) is_sending: bool,
    /// The button that goes back to before it.
    pub(crate) rewind: Option<Control>,
    /// Its menu is open.
    pub(crate) is_rewinding: bool,
    pub(crate) is_open: bool,
    /// Opens or closes it.
    pub(crate) toggle: Press,
}

impl Prompt<'_> {
    pub(crate) fn draw(mut self, width: Pixels, window: &Window, cx: &App) -> Stateful<Div> {
        let has_text = !self.text.trim().is_empty();
        let name = names::prompt(self.id);
        let has_any = has_text || self.attached.is_some();
        let (rewind, sender) = (self.rewind.take(), self.sender.take());
        let below = self.below(rewind, has_text, has_any, is_compact(window), cx);
        let bubble = self.bubble(has_text, width, cx);
        // The mouse can be anywhere over the message, but not beside it.
        let content = div()
            .group(name.as_str().to_owned())
            .max_w_full()
            .flex()
            .flex_col()
            .items_end()
            .children(sender)
            .child(bubble)
            .child(below);
        div()
            .flex()
            .justify_end()
            .w_full()
            .child(content)
            .named(name)
    }

    fn bubble(self, has_text: bool, width: Pixels, cx: &App) -> Div {
        let preview = Preview {
            above: attached::height(self.attached.is_some(), has_text),
            more: names::more(self.id),
            letters: has_text.then_some(self.letters),
            attached: self.attached,
            width,
            is_open: self.is_open,
            toggle: self.toggle,
        };
        div()
            .max_w_full()
            .p(PADDING)
            .rounded(radius::XL2)
            .rounded_tr(radius::SM)
            .bg(cx.theme().colors.surface3)
            .child(preview)
    }

    /// Its place stays free while there is nothing to see.
    fn below(
        &self,
        rewind: Option<Control>,
        has_text: bool,
        has_any: bool,
        is_compact: bool,
        cx: &App,
    ) -> Div {
        let copy = has_text.then(|| {
            let text = self.text.to_owned();
            let name = names::copy_prompt(self.id);
            let copy = CopyButton::new(name, "Copy message", move || text.clone());
            div().mr(px(-4.)).child(copy)
        });
        let is_ready = !self.is_sending && has_any;
        let row = div().flex().items_center().h_6().gap_2().mt_2();
        if !is_ready {
            return row;
        }
        let row = row.child(
            div()
                .text_size(DETAILS)
                .text_color(cx.theme().colors.foreground_muted)
                .child(self.when.clone())
                .named(names::prompt_time(self.id)),
        );
        let row = row.children(rewind);
        if is_compact || self.is_rewinding || Pointer::of(cx).is_finger() {
            return row.children(copy);
        }
        let group = names::prompt(self.id).as_str().to_owned();
        row.opacity(0.)
            .group_hover(group, |style| style.opacity(1.))
            .children(copy)
    }
}

/// What is in the bubble of a prompt, and only the start of it if it is long.
#[derive(IntoElement)]
struct Preview {
    letters: Option<Letters>,
    attached: Option<Attached>,
    /// What the attachments take.
    above: Pixels,
    /// Of the row.
    width: Pixels,
    is_open: bool,
    /// The button that shows the rest.
    more: Name,
    toggle: Press,
}

impl RenderOnce for Preview {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let height = self.letters.as_ref().map_or(px(0.), |letters| {
            self.above + letters.height(room(self.width), window, cx)
        });
        let is_long = height > PREVIEW;
        let body = div()
            .relative()
            .max_w_full()
            .children(self.attached)
            .children(self.letters)
            .when(is_long && !self.is_open, |body| {
                let color = cx.theme().colors.surface3;
                let fade = linear_gradient(
                    0.,
                    linear_color_stop(color, 0.),
                    linear_color_stop(gpui::Hsla::from(color).opacity(0.), 1.),
                );
                body.h(PREVIEW).overflow_hidden().child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(FADE)
                        .bg(fade),
                )
            });
        let more = is_long.then(|| more(self.more, self.is_open, self.toggle, cx));
        div().max_w_full().child(body).children(more)
    }
}

/// The button that shows all of a prompt, or less of it again.
fn more(name: Name, is_open: bool, toggle: Press, cx: &App) -> Div {
    let theme = cx.theme();
    let label = if is_open { "Show less" } else { "Show more" };
    let hovered = theme.colors.foreground;
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .text_size(theme.font_sizes.sm)
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(theme.colors.foreground_muted)
        .hover(move |style| style.text_color(hovered))
        .child(label);
    let button = Control::new(name, button, Ring::Around(radius::FULL)).on_click(toggle);
    div()
        .flex()
        .when(is_open, |row| row.mt(OPEN_GAP))
        .child(button)
}

/// How much higher a long prompt is when it shows everything, in a row of this width.
/// `above` is what the attachments take.
pub(crate) fn hidden_height(
    letters: &Letters,
    above: Pixels,
    width: Pixels,
    window: &Window,
    cx: &mut App,
) -> Pixels {
    above + letters.height(room(width), window, cx) - PREVIEW + OPEN_GAP
}

/// What a bubble has inside, in a row of this width.
pub(crate) fn room(width: Pixels) -> Pixels {
    width - PADDING * 2.
}

/// With `is_whole`, also a very long one shows all of it.
pub(crate) fn reply(
    text: &str,
    is_whole: bool,
    growth: Growth,
    placed: &Placed,
    shelf: &Shelf,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let id = placed.item.id();
    let start = capped(text).filter(|_| !is_whole);
    let is_done = growth == Growth::Complete;
    let notice = start.filter(|_| is_done).map(|_| {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        div()
            .mt_3()
            .text_size(size)
            .line_height(font::line_height(size, window))
            .italic()
            .text_color(theme.colors.foreground_muted)
            .child(format!("This message was capped ({} bytes).", text.len()))
            .named(names::capped(id))
    });
    div()
        .w_full()
        .pt_3()
        .when(!placed.is_close_to_footer, |message| message.pb_3())
        .child(
            shelf
                .prose(0, start.unwrap_or(text))
                .growing(growth)
                .with_commands(),
        )
        .children(notice)
        .named(names::reply(id))
}
