//! The button that copies a message.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, ClipboardItem, Role, Task, Window, div};
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon};

const COPIED: Duration = Duration::from_millis(1500);

#[derive(IntoElement)]
pub(crate) struct CopyButton {
    name: Name,
    label: &'static str,
    text: Rc<dyn Fn() -> String>,
}

impl CopyButton {
    pub(crate) fn new(
        name: Name,
        label: &'static str,
        text: impl Fn() -> String + 'static,
    ) -> Self {
        Self {
            name,
            label,
            text: Rc::new(text),
        }
    }
}

/// Set for a while after a click.
type Copied = Option<Task<()>>;

impl RenderOnce for CopyButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { name, label, text } = self;
        let copied = window.use_keyed_state(
            gpui::SharedString::from(name.as_str().to_owned()),
            cx,
            |_, _| Copied::None,
        );
        let (drawing, label) = match copied.read(cx) {
            Some(_) => (Icon::Check, "Copied"),
            None => (Icon::Copy, label),
        };
        let theme = cx.theme();
        let hovered = theme.colors.foreground;
        let drawing = drawing
            .draw(icon::SM, Sizing::Pointer)
            .text_color(theme.colors.foreground_muted)
            .group_hover(name.as_str().to_owned(), move |style| {
                style.text_color(hovered)
            });
        let button = div()
            .named(name.clone())
            .group(name.as_str().to_owned())
            .role(Role::Button)
            .aria_label(label)
            .cursor_pointer()
            .p_1()
            .child(drawing);
        Control::new(name, button, Ring::Missing).on_click(Box::new(move |_, _, cx| {
            let text = text();
            if text.is_empty() {
                return;
            }
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            copied.update(cx, |copied, cx| {
                let wait = cx.background_executor().timer(COPIED);
                *copied = Some(cx.spawn(async move |copied, cx| {
                    wait.await;
                    let _ = copied.update(cx, |copied, cx| {
                        *copied = None;
                        cx.notify();
                    });
                }));
                cx.notify();
            });
        }))
    }
}
