//! The box as large as the area that it is in, for a long message on a phone. It is the same box with
//! the same field, so the caret stays where it is.

use gpui::prelude::*;
use gpui::{AnyElement, Context, MouseButton, Pixels, Role, SharedString, Window, div};
use paseo_ui::alert;
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::shortcuts::MESSAGE_INPUT;
use paseo_ui::text_field::Kind;
use paseo_ui::theme::{ActiveTheme, icon, radius};

use super::{BoxEvent, MessageBox, kind};
use crate::names;
use crate::sizes::{Sizes, is_compact};

/// A text with more lines than this can be enlarged.
const FEW: usize = 2;
/// Browsers press the icon together to this size. Paseo's phone app draws it as large as it is meant.
const PRESSED: Option<Pixels> = if cfg!(target_os = "ios") {
    None
} else {
    Some(icon::XS)
};

impl MessageBox {
    /// Whether it wants the whole area that it is in, and not only the end of it.
    pub const fn is_large(&self) -> bool {
        self.is_large
    }

    /// For Escape, wherever the caret is. It takes back one thing at a time.
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_large {
            self.set_large(false, cx);
        } else {
            self.stop(window, cx);
        }
    }

    pub(super) fn set_large(&mut self, is_large: bool, cx: &mut Context<Self>) {
        if self.is_large != is_large {
            self.is_large = is_large;
            self.follow_typed(cx);
            cx.emit(BoxEvent::Resized);
            cx.notify();
        }
    }

    pub(super) fn field_kind(&self, window: &Window) -> Kind {
        if self.is_large {
            Kind::Page
        } else {
            kind(window)
        }
    }

    /// The button that enlarges the box, over the end of its first line.
    pub(super) fn draw_enlarge(&self, sizes: Sizes, cx: &Context<Self>) -> Option<AnyElement> {
        let button = Self::toggle(names::ENLARGE, "Fullscreen", Icon::Maximize2, sizes, cx);
        let place = div().absolute().top_0().right(-rail(sizes)).child(button);
        (self.rows > FEW).then(|| place.into_any_element())
    }

    pub(super) fn draw_large(
        &self,
        sizes: Sizes,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let shrink = Self::toggle(names::SHRINK, "Exit fullscreen", Icon::Minimize2, sizes, cx);
        let error = self.error.clone();
        let error = error.map(|error| alert::error(names::ERROR, error, window, cx));
        div()
            .named(names::LARGE)
            .key_context(MESSAGE_INPUT)
            .size_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .bg(cx.theme().colors.surface1)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .justify_end()
                    .mr(-rail(sizes))
                    .child(shrink),
            )
            .child(div().flex_1().min_h_0().flex().child(self.draw_text(
                is_compact(window),
                sizes,
                window,
                cx,
            )))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(error)
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .child(self.draw_disc(sizes, window, cx)),
                    ),
            )
    }

    fn toggle(
        name: Name,
        label: &'static str,
        drawing: Icon,
        sizes: Sizes,
        cx: &Context<Self>,
    ) -> Control {
        let colors = &cx.theme().colors;
        let (far, near) = (colors.foreground_muted, colors.foreground);
        let group = SharedString::from(name.as_str().to_owned());
        let drawing = drawing.draw(PRESSED.unwrap_or(sizes.glyph), sizes.sizing);
        let drawing = drawing.text_color(far);
        let button = div()
            .named(name.clone())
            .group(group.clone())
            .role(Role::Button)
            .aria_label(label)
            .flex_none()
            .size(sizes.row)
            .rounded(radius::FULL)
            .active(|button| button.opacity(0.85))
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    // The caret stays in the text.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .child(drawing.group_hover(group, move |style| style.text_color(near))),
            );
        let own = cx.weak_entity();
        Control::new(name, button, Ring::Around(radius::FULL)).on_click(Box::new(
            move |_, _, cx| {
                // The box may be gone by then.
                let _ = own.update(cx, |own, cx| own.set_large(!own.is_large, cx));
            },
        ))
    }
}

/// How far the button reaches beyond the text, so that its lines end where the text does. They begin
/// two of 24 parts inside the icon.
fn rail(sizes: Sizes) -> Pixels {
    (sizes.row - sizes.glyph) / 2. + sizes.glyph * 2. / 24.
}
