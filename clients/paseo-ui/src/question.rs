//! What a person has to answer before something is done that can't be undone.
//!
//! ```ignore
//! let answer = question::ask(Question::new("Close terminal?", "…", "Close"), window, cx);
//! cx.spawn(async move |…| if answer.await { … });
//! ```
//!
//! macOS shows its own dialog, as Paseo does everywhere. GPUI has none on other systems, so there it
//! is drawn in the window.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, Context, EventEmitter, FocusHandle, Focusable, FontWeight,
    Global, KeyDownEvent, PromptButton, PromptHandle, PromptLevel, PromptResponse,
    RenderablePromptHandle, Role, SharedString, Task, Toggled, Window, div, px,
};

use crate::control::{Control, Ring};
use crate::font::{self, lines};
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::overlay::Overlay;
use crate::pointer::Pointer;
use crate::popup::{focus_beside, is_compact};
use crate::shell::{FocusNext, FocusPrevious};
use crate::system_view::{covers, shades};
use crate::text_button::{Look, TextButton};
use crate::theme::{ActiveTheme, icon, radius};

// Paseo has no names for them, because the system draws them.
pub const QUESTION: Name = Name::new("question");
pub const YES: Name = Name::new("question-yes");
pub const NO: Name = Name::new("question-no");
pub const TICK: Name = Name::new("question-tick");

const FADE: Duration = Duration::from_millis(160);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub title: SharedString,
    pub text: SharedString,
    /// What the button says that does it.
    pub yes: SharedString,
    /// What the other one says, which is "Cancel" for most questions.
    pub no: SharedString,
}

impl Question {
    pub fn new(
        title: impl Into<SharedString>,
        text: impl Into<SharedString>,
        yes: impl Into<SharedString>,
    ) -> Self {
        Self {
            title: title.into(),
            text: text.into(),
            yes: yes.into(),
            no: "Cancel".into(),
        }
    }

    #[must_use]
    pub fn no(mut self, no: impl Into<SharedString>) -> Self {
        self.no = no.into();
        self
    }
}

/// Ends with whether the answer is yes. Nothing else can be done in the window before.
pub fn ask(question: Question, window: &mut Window, cx: &mut App) -> Task<bool> {
    let Question {
        title,
        text,
        yes,
        no,
    } = question;
    // Return is for the first one.
    let buttons = [PromptButton::ok(yes), PromptButton::cancel(no)];
    let level = PromptLevel::Warning;
    show(level, &title, Some(&text), &buttons, window, cx)
}

/// Asks with something to tick, such as "Don't ask again". Ends with whether the answer is yes, and whether it is ticked.
///
/// The question of macOS that GPUI knows has no place for that, so this one is drawn in the window everywhere.
pub fn ask_with_tick(
    question: Question,
    tick: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Task<(bool, bool)> {
    let is_ticked = Rc::new(Cell::new(false));
    let tick = Tick {
        label: tick.into(),
        is_on: is_ticked.clone(),
    };
    cx.set_prompt_builder(move |_, title, text, buttons, handle, window, cx| {
        let tick = Some(tick.clone());
        build((title, text, buttons), tick, handle, window, cx)
    });
    let answer = ask(question, window, cx);
    if cx.has_global::<InWindow>() {
        draw_in_window(cx);
    } else {
        cx.reset_prompt_builder();
    }
    cx.spawn(async move |_| (answer.await, is_ticked.get()))
}

/// Shows something that a person only has to read, or that they agree to if it `asks`.
pub fn say(text: &str, asks: bool, window: &mut Window, cx: &mut App) -> Task<bool> {
    let buttons = [PromptButton::ok("OK"), PromptButton::cancel("Cancel")];
    let buttons = &buttons[..if asks { 2 } else { 1 }];
    show(PromptLevel::Info, text, None, buttons, window, cx)
}

fn show(
    level: PromptLevel,
    title: &str,
    text: Option<&str>,
    buttons: &[PromptButton],
    window: &mut Window,
    cx: &mut App,
) -> Task<bool> {
    let answer = window.prompt(level, title, text, buttons, cx);
    let overlay = Overlay::new(cx);
    cx.spawn(async move |cx| {
        let is_yes = answer.await == Ok(0);
        drop(overlay);
        // A view of the system below it gets input again.
        cx.refresh();
        is_yes
    })
}

pub(crate) fn init(cx: &mut App) {
    if !cfg!(target_os = "macos") {
        draw_in_window(cx);
    }
}

/// All questions are drawn there.
struct InWindow;

impl Global for InWindow {}

/// Also where the system has a dialog of its own.
pub(crate) fn draw_in_window(cx: &mut App) {
    cx.set_global(InWindow);
    cx.set_prompt_builder(|_, title, text, buttons, handle, window, cx| {
        build((title, text, buttons), None, handle, window, cx)
    });
}

#[derive(Clone)]
struct Tick {
    label: SharedString,
    is_on: Rc<Cell<bool>>,
}

fn build(
    (title, text, buttons): (&str, Option<&str>, &[PromptButton]),
    tick: Option<Tick>,
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let view = cx.new(|cx| Dialog {
        title: title.to_owned().into(),
        text: text.map(|text| text.to_owned().into()),
        buttons: buttons.to_vec(),
        tick,
        focus: cx.focus_handle(),
    });
    handle.with_view(view, window, cx)
}

struct Dialog {
    title: SharedString,
    text: Option<SharedString>,
    buttons: Vec<PromptButton>,
    tick: Option<Tick>,
    focus: FocusHandle,
}

impl EventEmitter<PromptResponse> for Dialog {}

impl Focusable for Dialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Dialog {
    fn hear_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let cancels = match &*event.keystroke.key {
            "escape" => true,
            // A button that has the keyboard hears it by itself.
            "enter" if self.focus.is_focused(window) => false,
            _ => return,
        };
        let is_meant = |button: &PromptButton| button.is_cancel() == cancels;
        let answer = self.buttons.iter().position(is_meant);
        // Where there is nothing to decide, both keys press the only button.
        let answer = answer.or((self.buttons.len() == 1).then_some(0));
        if let Some(answer) = answer {
            cx.stop_propagation();
            cx.emit(PromptResponse(answer));
        }
    }
}

impl Tick {
    fn draw(&self, window: &mut Window, cx: &mut Context<Dialog>) -> Control {
        let is_on = self.is_on.get();
        let theme = cx.theme();
        let (colors, size) = (&theme.colors, theme.font_sizes.sm);
        let square = div()
            .size_4()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::SM)
            .border_1()
            .map(|square| match is_on {
                true => square.border_color(colors.accent).bg(colors.accent).child(
                    Icon::Check
                        .draw_thick(icon::XS)
                        .text_color(colors.accent_foreground),
                ),
                false => square.border_color(colors.border_accent),
            });
        let line = div()
            .named(TICK)
            .role(Role::CheckBox)
            .aria_label(self.label.clone())
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .mt_2()
            .flex()
            .items_center()
            .gap_2()
            .text_size(size)
            .line_height(crate::card::line(size, window))
            .text_color(colors.foreground)
            .child(square)
            .child(self.label.clone());
        let own = self.is_on.clone();
        Control::new(TICK, line, Ring::Around(radius::SM)).on_click(Box::new(cx.listener(
            move |_, _, _, cx| {
                own.set(!own.get());
                cx.notify();
            },
        )))
    }
}

impl Render for Dialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizing = if is_compact(window) || Pointer::of(cx).is_finger() {
            Sizing::Touch
        } else {
            Sizing::Pointer
        };
        let tick = self.tick.clone().map(|tick| tick.draw(window, cx));
        let theme = cx.theme();
        let (colors, size, line) = (&theme.colors, theme.font_sizes.base, lines(window).0);
        // The one that does it is at the end.
        let buttons = self
            .buttons
            .iter()
            .enumerate()
            .rev()
            .map(|(answer, button)| {
                let (name, look) = match button.is_cancel() {
                    true => (NO, Look::Second),
                    false => (YES, Look::Main),
                };
                TextButton::new(name, button.label().clone(), look)
                    .draw(sizing, window, cx)
                    .on_click(Box::new(cx.listener(move |_, _, _, cx| {
                        cx.emit(PromptResponse(answer));
                    })))
                    .flex_1()
            });
        let card = div()
            .named(QUESTION)
            .role(Role::AlertDialog)
            .aria_label(self.title.clone())
            .w_full()
            .max_w(px(400.))
            .p_6()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(radius::XL)
            .border_1()
            .border_color(colors.border_accent)
            .bg(colors.surface0)
            .child(covers(radius::XL))
            .text_size(size)
            .line_height(line)
            .child(
                div()
                    .id("question-title")
                    // It can be the text of a web page.
                    .max_h(window.viewport_size().height * 0.6)
                    .overflow_y_scroll()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.foreground)
                    .child(self.title.clone()),
            )
            .children(
                self.text
                    .clone()
                    .map(|text| div().text_color(colors.foreground_muted).child(text)),
            )
            // It is only as wide as its text.
            .children(tick.map(|tick| div().flex().child(tick)))
            .child(div().mt_4().flex().gap_3().children(buttons));
        div()
            .size_full()
            // It is drawn beside the shell, not in it, and a browser has no font for the system.
            .font_family(font::interface(cx))
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::hear_key))
            .on_action(cx.listener(|dialog, _: &FocusNext, window, cx| {
                focus_beside(&dialog.focus, false, window, cx);
            }))
            .on_action(cx.listener(|dialog, _: &FocusPrevious, window, cx| {
                focus_beside(&dialog.focus, true, window, cx);
            }))
            .bg(gpui::black().opacity(0.55))
            .child(shades(0.55))
            .p_6()
            .flex()
            .items_center()
            .justify_center()
            .child(card)
            .with_animation("coming", Animation::new(FADE), Styled::opacity)
    }
}
