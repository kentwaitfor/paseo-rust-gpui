//! The bar in which the user looks for a text in what is to see.
//!
//! It knows nothing of what is searched. Its owner hears what the user wants, and says how many
//! matches there are.

use gpui::prelude::*;
use gpui::{
    Context, Entity, EventEmitter, Focusable, KeyDownEvent, Keystroke, MouseButton, Pixels, Role,
    SharedString, Subscription, TextInputAction, Window, div, px,
};

use crate::button::{Place, icon_button};
use crate::color::Color;
use crate::control::{Control, Tooltip};
use crate::floating::Side;
use crate::form::ring;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::shell::viewport;
use crate::shortcut::Keyboard;
use crate::text_field::{Help, Kind, TextField, TextFieldEvent};
use crate::theme::{ActiveTheme, radius};

const WIDTH: Pixels = px(340.);
const LEAST_HEIGHT: Pixels = px(28.);

/// What the user wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindEvent {
    /// The text is another one now.
    Changed,
    Next,
    Previous,
    Close,
}

/// How many matches there are, as far as the user has to know.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Found {
    /// Nobody searched yet, or for nothing.
    #[default]
    Unsaid,
    Searching,
    /// What has the match is not there yet.
    Loading,
    Failed,
    Matches {
        /// Counted from 0. `None` if none of them is chosen.
        chosen: Option<usize>,
        total: usize,
        /// There are more, which nobody counted.
        has_more: bool,
    },
}

impl Found {
    fn text(self) -> SharedString {
        match self {
            Self::Unsaid => SharedString::default(),
            Self::Searching => "Searching…".into(),
            Self::Loading => "Loading…".into(),
            Self::Failed => "Failed".into(),
            Self::Matches { total: 0, .. } => "No matches".into(),
            Self::Matches {
                chosen,
                total,
                has_more,
            } => {
                let more = if has_more { "+" } else { "" };
                match chosen {
                    Some(chosen) => format!("{} of {total}{more}", chosen + 1).into(),
                    None => format!("{total}{more} matches").into(),
                }
            }
        }
    }

    const fn can_go(self) -> bool {
        matches!(self, Self::Matches { total: 1.., .. })
    }
}

/// Paseo has no names for them.
pub struct Names;

impl Names {
    pub fn field(bar: &Name) -> Name {
        Name::of(bar.as_str(), "field")
    }

    pub fn found(bar: &Name) -> Name {
        Name::of(bar.as_str(), "found")
    }

    pub fn previous(bar: &Name) -> Name {
        Name::of(bar.as_str(), "previous")
    }

    pub fn next(bar: &Name) -> Name {
        Name::of(bar.as_str(), "next")
    }

    pub fn close(bar: &Name) -> Name {
        Name::of(bar.as_str(), "close")
    }
}

pub struct FindBar {
    name: Name,
    field: Entity<TextField>,
    found: Found,
    _heard: Subscription,
}

impl EventEmitter<FindEvent> for FindBar {}

impl FindBar {
    pub fn new(name: Name, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let bar = cx.weak_entity();
        let field = cx.new(|cx| {
            let label = "Find in pane";
            let field = TextField::new(Names::field(&name), label, Kind::Line, window, cx);
            let mut field = field
                .clear_placeholder()
                .help(Help {
                    knows_words: false,
                    action: TextInputAction::Search,
                })
                .on_key(move |key, window, cx| {
                    let hear =
                        |bar: &mut Self, cx: &mut Context<Self>| bar.hear_key(key, window, cx);
                    // The field is in the bar, so the bar is there.
                    bar.update(cx, hear).unwrap_or(false)
                });
            field.set_placeholder(label, cx);
            field
        });
        Self {
            name,
            _heard: cx.subscribe(&field, |_, _, event, cx| match event {
                TextFieldEvent::Changed => cx.emit(FindEvent::Changed),
                // The Return key of a phone comes without a key.
                TextFieldEvent::Return => cx.emit(FindEvent::Next),
                TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
                TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => {}
            }),
            field,
            found: Found::default(),
        }
    }

    pub fn text<'a>(&self, cx: &'a gpui::App) -> &'a str {
        self.field.read(cx).text()
    }

    pub fn show(&mut self, found: Found, cx: &mut Context<Self>) {
        if self.found != found {
            self.found = found;
            cx.notify();
        }
    }

    /// The next letter replaces what is there.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select(0..field.text().len(), window, cx);
        });
    }

    fn hear_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if is_find(key, Keyboard::of(cx)) {
            self.focus(window, cx);
            return true;
        }
        cx.emit(match &*key.key {
            "escape" => FindEvent::Close,
            "enter" if key.modifiers.shift => FindEvent::Previous,
            "enter" => FindEvent::Next,
            _ => return false,
        });
        true
    }

    /// Escape also closes it from its buttons.
    fn hear_other_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !self.field.read(cx).is_composing() {
            cx.stop_propagation();
            cx.emit(FindEvent::Close);
        }
    }

    fn draw_field(
        &self,
        height: Pixels,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let small = theme.font_sizes.sm;
        let is_focused = self.field.focus_handle(cx).is_focused(window);
        let border = match is_focused {
            true => theme.colors.border_focus,
            false => Color::TRANSPARENT,
        };
        let found = self.found.text();
        let field = self.field.clone();
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h(height)
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded(radius::MD)
            .border_1()
            .border_color(border)
            .bg(theme.colors.surface2)
            .text_size(small)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                // The field itself puts the caret where the mouse is.
                if !field.focus_handle(cx).is_focused(window) {
                    field.focus_handle(cx).focus(window, cx);
                }
            })
            .children(is_focused.then(|| ring(radius::MD, theme.colors.accent)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_height((small * 1.4).round())
                    .text_color(theme.colors.foreground)
                    .child(self.field.clone()),
            )
            // Also while it is empty, as in the original, where its gap stays.
            .child(
                div()
                    .named(Names::found(&self.name))
                    .role(Role::Status)
                    .aria_label("Find matches")
                    .aria_value(found.clone())
                    .flex_none()
                    .text_color(theme.colors.foreground_muted)
                    .child(found),
            )
    }

    fn draw_button(
        &self,
        (name, label): (Name, &'static str),
        icon: Icon,
        event: FindEvent,
        sizing: Sizing,
        cx: &Context<Self>,
    ) -> Control {
        let theme = cx.theme();
        let muted = theme.colors.foreground_muted;
        let is_disabled = event != FindEvent::Close && !self.found.can_go();
        icon_button((name, label), icon, muted, Place::Block, sizing, theme)
            .disabled(is_disabled)
            .tooltip(Tooltip::new(label, Side::Bottom).small())
            .on_click(Box::new(cx.listener(move |_, _, _, cx| cx.emit(event))))
    }
}

/// Whether a key opens the bar, as the system's other apps have it. On a Mac, Control+F moves the
/// caret.
pub fn is_find(key: &Keystroke, keyboard: Keyboard) -> bool {
    let held = key.modifiers;
    let (main, other) = match keyboard {
        Keyboard::Mac => (held.platform, held.control),
        Keyboard::Other => (held.control, held.platform),
    };
    main && !other && !held.shift && !held.alt && key.key == "f"
}

impl Render for FindBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizing = match viewport(window).is_compact() {
            true => Sizing::Touch,
            false => Sizing::Pointer,
        };
        let height = LEAST_HEIGHT.max(Place::Block.size(sizing));
        let button = |name, icon, event| self.draw_button(name, icon, event, sizing, cx);
        let previous = (Names::previous(&self.name), "Previous match");
        let next = (Names::next(&self.name), "Next match");
        let close = (Names::close(&self.name), "Close Find");
        let row = div()
            .flex()
            .items_center()
            .gap_1()
            .child(self.draw_field(height, window, cx))
            .child(button(previous, Icon::ArrowUp, FindEvent::Previous))
            .child(button(next, Icon::ArrowDown, FindEvent::Next))
            .child(button(close, Icon::X, FindEvent::Close));
        let theme = cx.theme();
        div()
            .named(self.name.clone())
            .aria_label("Find")
            .occlude()
            .w(WIDTH)
            .max_w_full()
            .flex()
            .gap_1()
            .p(px(6.))
            .rounded(radius::LG)
            .border_1()
            .border_color(theme.colors.border_accent)
            .bg(theme.colors.surface1)
            .shadow(vec![theme.shadows.md.cast()])
            .on_key_down(cx.listener(Self::hear_other_key))
            // One row below the other. The original has a second one where text can be replaced.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(row),
            )
    }
}
