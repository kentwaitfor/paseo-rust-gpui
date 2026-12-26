//! A card with questions of an agent, of which one shows at a time.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, Focusable, MouseButton,
    Pixels, Role, ScrollHandle, SharedString, Subscription, Toggled, Window, div, px,
};
use paseo_chat::{Answers, Choice, Questions};
use paseo_protocol::AgentPermissionResponse;
use paseo_ui::color::Color;
use paseo_ui::content::Selection;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font::{self, line_height};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_ui::{alert, form};

use crate::approval::{Button, buttons, card};
use crate::names;
use crate::row::is_compact;
use crate::scroll::{Capped, keep};
use crate::texts::{Prose, Shelf};

/// The card takes no more of the window, so that its buttons stay in sight.
const MOST: f32 = 0.45;
const MOST_OF_PREVIEW: Pixels = px(240.);
const FAILED: &str = "Could not send your response. Try again.";

pub(crate) struct QuestionForm {
    id: String,
    shelf: Shelf,
    answers: Answers,
    /// For an answer in the user's own words.
    field: Option<(Entity<TextField>, Subscription)>,
    sent: Option<Sent>,
    has_failed: bool,
    scroll: ScrollHandle,
}

/// What is on its way to the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sent {
    Answers,
    Dismissal,
}

impl EventEmitter<AgentPermissionResponse> for QuestionForm {}

impl QuestionForm {
    pub(crate) fn new(
        id: String,
        shelf: Shelf,
        questions: Questions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut form = Self {
            id,
            shelf,
            answers: Answers::new(questions),
            field: None,
            sent: None,
            has_failed: false,
            scroll: ScrollHandle::new(),
        };
        form.make_field(window, cx);
        form
    }

    pub(crate) fn asks(&self, questions: &Questions) -> bool {
        self.answers.questions() == questions
    }

    pub(crate) fn is_writing(&self, window: &Window, cx: &App) -> bool {
        let field = self.field.as_ref();
        field.is_some_and(|(field, _)| field.focus_handle(cx).is_focused(window))
    }

    /// The daemon has answered, or did not.
    pub(crate) fn answered(&mut self, is_ok: bool, cx: &mut Context<Self>) {
        self.sent = None;
        self.has_failed = !is_ok;
        self.lock(false, cx);
        cx.notify();
    }

    fn lock(&self, is_locked: bool, cx: &mut Context<Self>) {
        if let Some((field, _)) = &self.field {
            field.update(cx, |field, cx| field.set_disabled(is_locked, cx));
        }
    }

    fn make_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let question = self.answers.question();
        if !question.takes_text {
            self.field = None;
            return;
        }
        let name = names::own_answer(&self.id);
        let field = cx.new(|cx| {
            let label = question.text.clone();
            let mut field = TextField::new(name, label, Kind::Line, window, cx);
            field.set_placeholder(question.placeholder().to_owned(), cx);
            field.set_text(self.answers.text(), window, cx);
            field
        });
        let heard = cx.subscribe_in(&field, window, Self::hear_field);
        self.field = Some((field, heard));
    }

    fn hear_field(
        &mut self,
        field: &Entity<TextField>,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextFieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                self.answers.write(text);
            }
            TextFieldEvent::Return => self.go_on(window, cx),
            TextFieldEvent::Focused | TextFieldEvent::Blurred => {}
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => return,
        }
        cx.notify();
    }

    fn go_to(&mut self, question: usize, window: &mut Window, cx: &mut Context<Self>) {
        if question == self.answers.at() {
            return;
        }
        self.answers.go_to(question);
        self.scroll = ScrollHandle::new();
        self.make_field(window, cx);
        cx.notify();
    }

    fn choose(&mut self, choice: usize, window: &Window, cx: &mut Context<Self>) {
        self.answers.choose(choice);
        if let Some((field, _)) = &self.field {
            let text = self.answers.text();
            field.update(cx, |field, cx| {
                if field.text() != text {
                    field.set_text(text, window, cx);
                }
            });
        }
        cx.notify();
    }

    /// Goes to the next question, or sends the answers.
    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sent.is_some() || !self.answers.can_go_on() {
            return;
        }
        if self.answers.is_last() {
            self.send(Sent::Answers, cx);
        } else {
            self.go_to(self.answers.at() + 1, window, cx);
        }
    }

    fn send(&mut self, what: Sent, cx: &mut Context<Self>) {
        if self.sent.is_some() {
            return;
        }
        self.sent = Some(what);
        self.has_failed = false;
        self.lock(true, cx);
        cx.emit(match what {
            Sent::Answers => self.answers.submit(),
            Sent::Dismissal => self.answers.dismiss(),
        });
        cx.notify();
    }

    /// What a press does, unless an answer is on its way.
    fn press(
        &self,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Option<Press> {
        let own = cx.weak_entity();
        self.sent.is_none().then(|| -> Press {
            Box::new(move |_, window, cx| {
                // The card may be gone by then.
                let _ = own.update(cx, |own, cx| act(own, window, cx));
            })
        })
    }

    /// The questions by their headers. One alone needs none.
    fn draw_row(&self, window: &Window, cx: &Context<Self>) -> Option<impl IntoElement> {
        let all = self.answers.questions().all();
        if all.len() < 2 {
            return None;
        }
        let theme = cx.theme();
        let colors = &theme.colors;
        let size = theme.font_sizes.base;
        let questions = all.iter().enumerate().map(|(at, question)| {
            let is_shown = at == self.answers.at();
            let color = if is_shown {
                colors.foreground
            } else {
                colors.foreground_muted
            };
            let check = self.answers.is_answered(at).then(|| {
                let check = Icon::Check.draw(icon::XS, Sizing::Pointer);
                check.flex_none().text_color(color)
            });
            let name = names::go_to_question(&self.id, at);
            let highlight = colors.surface2;
            let button = div()
                .named(name.clone())
                .role(Role::Tab)
                .aria_label(format!("Question {} of {}", at + 1, all.len()))
                .aria_selected(is_shown)
                .max_w_full()
                .min_h(px(28.))
                .px_2()
                .py_1()
                .rounded(radius::MD)
                .border_1()
                .border_color(if is_shown {
                    colors.border_focus
                } else {
                    colors.border_accent
                })
                .bg(if is_shown { highlight } else { colors.surface1 })
                .flex()
                .items_center()
                .gap_1()
                .text_size(size)
                .line_height(line_height(size, window))
                .text_color(color)
                .cursor_pointer()
                .hover(move |style| style.bg(highlight))
                .active(|style| style.opacity(0.9))
                .children(check)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(&question.header)),
                );
            let press = self.press(move |form, window, cx| form.go_to(at, window, cx), cx);
            control(name, button, press)
        });
        let questions: Vec<_> = questions.collect();
        let row = div()
            .named(names::questions_row(&self.id))
            .role(Role::TabList)
            .flex_none()
            .px_3()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .children(questions);
        Some(row)
    }

    /// One of the texts of the question that shows.
    fn prose(&self, part: usize, text: &str) -> Prose {
        self.shelf.prose((self.answers.at() << 16) + part, text)
    }

    fn draw_choice(&self, at: usize, choice: &Choice, cx: &Context<Self>) -> AnyElement {
        let colors = &cx.theme().colors;
        let is_chosen = self.answers.is_chosen(at);
        let takes_many = self.answers.question().takes_many;
        let name = names::choice(&self.id, at);
        let preview = choice.preview.as_ref().map(|text| preview(&name, text, cx));
        let about = choice.about.as_ref();
        let selection = self.shelf.texts.read(cx).selection().clone();
        let about = about.map(|about| {
            let selection = selection.clone();
            div()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    selection.update(cx, |selection, _| selection.want_press());
                })
                .child(self.prose(2 + at * 2, about).small(true))
        });
        let content = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                self.prose(1 + at * 2, &choice.label)
                    .small(!is_chosen)
                    .not_selectable(),
            )
            .children(about)
            .children(preview);
        let highlight = colors.surface2;
        let row = div()
            .named(name.clone())
            .role(if takes_many {
                Role::CheckBox
            } else {
                Role::RadioButton
            })
            .aria_label(SharedString::from(&choice.label))
            .aria_toggled(Toggled::from(is_chosen))
            .px_3()
            .py_2()
            .rounded(radius::MD)
            .flex()
            .items_start()
            .gap_2()
            .when(is_chosen, |row| row.bg(highlight))
            .cursor_pointer()
            .hover(move |style| style.bg(highlight))
            .active(|style| style.opacity(0.9))
            .child(mark(is_chosen, takes_many, cx))
            .child(content);
        let press = self.press(move |form, window, cx| form.choose(at, window, cx), cx);
        control(
            name,
            row,
            press.map(|press| unless_selecting(press, selection)),
        )
    }

    fn draw_question(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let question = self.answers.question();
        let heading = div()
            .named(names::current_question(&self.id))
            .mx_3()
            .mb_1()
            .child(self.prose(0, &question.text).small(false));
        let choices = question.choices.iter().enumerate();
        let choices = choices.map(|(at, choice)| self.draw_choice(at, choice, cx));
        let choices: Vec<_> = choices.collect();
        let choices = (!choices.is_empty()).then(|| {
            let group = div()
                .id("choices")
                .flex()
                .flex_col()
                .gap_1()
                .children(choices);
            if question.takes_many {
                group
            } else {
                group
                    .role(Role::RadioGroup)
                    .aria_label(SharedString::from(&question.text))
            }
        });
        let sizing = if is_compact(window) || Pointer::of(cx).is_finger() {
            Sizing::Touch
        } else {
            Sizing::Pointer
        };
        let field = self.field.as_ref().map(|(field, _)| {
            let frame = Name::of(names::own_answer(&self.id).as_str(), "frame");
            let state = form::State::disabled(self.sent.is_some());
            form::field(frame, field, state, sizing, window, cx)
        });
        let error = self
            .has_failed
            .then(|| alert::error(names::questions_error(&self.id), FAILED, window, cx));
        let handle = self.scroll.clone();
        // The ring of the field needs some room.
        div()
            .named(names::questions_body(&self.id))
            .min_h_0()
            .m(-form::RING_EXTENT)
            .p(form::RING_EXTENT)
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&handle)
            .on_scroll(move |event, window, cx| keep(&handle, event, window, cx))
            .flex()
            .flex_col()
            .gap_3()
            .child(heading.flex_none())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(choices)
                    .children(field),
            )
            .children(error)
    }

    fn draw_buttons(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let dismiss = Button {
            name: names::dismiss_questions(&self.id),
            label: self.answers.questions().dismiss_label().to_owned().into(),
            icon: Icon::X,
            color: colors.foreground_muted,
            background: colors.surface1,
            border: colors.border_accent,
            highlight: colors.surface2,
            is_busy: self.sent == Some(Sent::Dismissal),
            press: self.press(|form, _, cx| form.send(Sent::Dismissal, cx), cx),
        };
        let is_last = self.answers.is_last();
        let press = self.press(Self::go_on, cx);
        let press = press.filter(|_| self.answers.can_go_on());
        let shade = |color: Color| match press {
            Some(_) => color,
            None => color.half_on(colors.surface1),
        };
        let (color, background) = (shade(colors.accent_foreground), shade(colors.accent));
        let go_on = Button {
            name: names::go_on(&self.id),
            label: if is_last { "Submit" } else { "Next" }.into(),
            icon: Icon::Check,
            color,
            background,
            border: background,
            highlight: background,
            is_busy: self.sent == Some(Sent::Answers),
            press,
        };
        buttons(is_compact(window))
            .child(dismiss.draw(window, cx))
            .child(go_on.draw(window, cx))
    }
}

/// The second click of two selects a word, and does not take back what the first one chose. Neither does dragging over
/// a text choose anything.
fn unless_selecting(press: Press, selection: Entity<Selection>) -> Press {
    Box::new(move |click, window, cx| {
        let is_mouse = matches!(click, ClickEvent::Mouse(_));
        let selects = || click.click_count() > 1 || selection.read(cx).copied().is_some();
        if !(is_mouse && selects()) {
            press(click, window, cx);
        }
    })
}

fn control(name: Name, button: gpui::Stateful<Div>, press: Option<Press>) -> AnyElement {
    let button = Control::new(name, button, Ring::Inside(radius::MD));
    match press {
        Some(press) => button.on_click(press).into_any_element(),
        None => button.into_any_element(),
    }
}

/// Shows whether something is chosen: a circle if only one can be, and otherwise a square.
fn mark(is_chosen: bool, takes_many: bool, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    let inside = is_chosen.then(|| {
        if takes_many {
            let check = Icon::Check.draw(icon::XS, Sizing::Pointer);
            check
                .text_color(colors.accent_foreground)
                .into_any_element()
        } else {
            let dot = div().size_2().rounded_full().bg(colors.accent);
            dot.into_any_element()
        }
    });
    div()
        .flex_none()
        .size(px(18.))
        .mt(px(2.))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(if is_chosen {
            colors.accent
        } else {
            colors.foreground_extra_muted
        })
        .bg(if is_chosen && takes_many {
            colors.accent
        } else {
            Color::TRANSPARENT
        })
        .rounded(if takes_many {
            radius::BASE
        } else {
            radius::FULL
        })
        .children(inside)
}

/// What a choice would look like. All of them show it, so that they can be compared.
fn preview(choice: &Name, text: &str, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let content = div()
        .px_4()
        .py_3()
        .font_family(font::code(cx))
        .text_size(theme.font_sizes.code)
        .line_height(px(20.))
        .text_color(theme.colors.foreground)
        .child(SharedString::from(text));
    // A finger moves the choice, and not what is inside.
    let content = if Pointer::of(cx).is_finger() {
        content.into_any_element()
    } else {
        Capped {
            name: names::preview(choice),
            most: MOST_OF_PREVIEW,
            latest: None,
            content: content.into_any_element(),
        }
        .into_any_element()
    };
    div()
        .rounded(radius::LG)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.surface0)
        .child(content)
        .into_any_element()
}

impl Render for QuestionForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        card(names::questions(&self.id), cx)
            .max_h(window.viewport_size().height * MOST)
            .gap_3()
            .children(self.draw_row(window, cx))
            .child(self.draw_question(window, cx))
            .child(self.draw_buttons(window, cx))
    }
}
