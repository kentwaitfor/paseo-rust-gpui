//! The sheet for one program that a person can start in a terminal.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Context, Entity, EventEmitter, Pixels, SharedString, Subscription, Task, Window, div, px,
};
use paseo_settings::host::Change;
use paseo_settings::terminals::{Draft, Profile, ProfileChange};
use paseo_ui::card::line;
use paseo_ui::form::{State, WRONG, field, hint, labeled};
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;

use crate::names;
use crate::tools::HostStore;

const FOCUS_AFTER: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Name,
    Command,
    Args,
}

/// What is wrong is shown from the press on "Save" until the person types there.
#[derive(Default)]
struct Wrong {
    name: bool,
    command: bool,
}

pub(crate) struct ProfileSheet {
    /// None for a new one.
    id: Option<String>,
    draft: Draft,
    name: Entity<TextField>,
    command: Entity<TextField>,
    args: Entity<TextField>,
    wrong: Wrong,
    problem: Option<SharedString>,
    is_saving: bool,
    store: Rc<dyn HostStore>,
    _heard: [Subscription; 3],
    _focus: Task<()>,
}

impl EventEmitter<Done> for ProfileSheet {}

impl ProfileSheet {
    pub(crate) fn new(
        profile: Option<&Profile>,
        store: Rc<dyn HostStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = profile.map(Draft::from).unwrap_or_default();
        let mut typed = |(name, label, example): (Name, &'static str, &'static str), text: &str| {
            cx.new(|cx| {
                let field = TextField::new(name, label, Kind::Line, window, cx);
                let mut field = field.clear_placeholder();
                field.set_placeholder(example, cx);
                field.set_text(text, window, cx);
                field
            })
        };
        let example = "--dangerously-skip-permissions";
        let name = typed((names::PROFILE_NAME, "Name", "Claude Code"), &draft.name);
        let command = (names::PROFILE_COMMAND, "Command", "claude");
        let command = typed(command, &draft.command);
        let args = typed((names::PROFILE_ARGS, "Arguments", example), &draft.args);
        let parts = [
            (&name, Part::Name),
            (&command, Part::Command),
            (&args, Part::Args),
        ];
        let heard = parts.map(|(field, part)| {
            cx.subscribe_in(field, window, move |this, field, event, window, cx| {
                this.hear(part, field, event, window, cx);
            })
        });
        let wait = cx.background_executor().timer(FOCUS_AFTER);
        let focus = cx.spawn_in(window, async move |sheet, cx| {
            wait.await;
            // The person may have closed it.
            let _ = sheet.update_in(cx, |sheet, window, cx| {
                sheet.name.update(cx, |field, cx| field.focus(window, cx));
            });
        });
        Self {
            id: profile.map(|profile| profile.id.clone()),
            draft,
            name,
            command,
            args,
            wrong: Wrong::default(),
            problem: None,
            is_saving: false,
            store,
            _heard: heard,
            _focus: focus,
        }
    }

    fn hear(
        &mut self,
        part: Part,
        field: &Entity<TextField>,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextFieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                match part {
                    Part::Name => (self.draft.name, self.wrong.name) = (text, false),
                    Part::Command => (self.draft.command, self.wrong.command) = (text, false),
                    Part::Args => self.draft.args = text,
                }
            }
            TextFieldEvent::Return => match part {
                Part::Name => self.command.update(cx, |field, cx| field.focus(window, cx)),
                Part::Command => self.args.update(cx, |field, cx| field.focus(window, cx)),
                Part::Args => {
                    window.blur(cx);
                    self.save(cx);
                }
            },
            TextFieldEvent::Focused | TextFieldEvent::Blurred => {}
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => return,
        }
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_saving {
            return;
        }
        self.problem = None;
        self.wrong = Wrong {
            name: self.draft.lacks_name(),
            command: self.draft.lacks_command(),
        };
        cx.notify();
        if self.wrong.name || self.wrong.command {
            return;
        }
        let draft = self.draft.clone();
        let change = match self.id.clone() {
            Some(id) => ProfileChange::Edit(id, draft),
            None => ProfileChange::Add(draft),
        };
        let saved = self.store.change(Change::TerminalProfile(change), cx);
        self.set_saving(true, cx);
        cx.spawn(async move |sheet, cx| {
            let saved = saved.await;
            let _ = sheet.update(cx, |sheet, cx| {
                sheet.set_saving(false, cx);
                match saved {
                    Ok(()) => cx.emit(Done),
                    Err(why) => sheet.problem = Some(why.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_saving(&mut self, is_saving: bool, cx: &mut Context<Self>) {
        self.is_saving = is_saving;
        for field in [&self.name, &self.command, &self.args] {
            field.update(cx, |field, cx| field.set_disabled(is_saving, cx));
        }
    }

    fn field(&self, part: Part, sizing: Sizing, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let (label, name, own, wrong) = match part {
            Part::Name => (
                "Name",
                names::PROFILE_NAME,
                &self.name,
                self.wrong.name.then_some("Name is required"),
            ),
            Part::Command => (
                "Command",
                names::PROFILE_COMMAND,
                &self.command,
                self.wrong.command.then_some("Command is required"),
            ),
            Part::Args => ("Arguments", names::PROFILE_ARGS, &self.args, None),
        };
        // Paseo gives only the text the color of a mistake here, not the frame.
        let state = if self.is_saving {
            State::Disabled
        } else {
            State::Usual
        };
        let frame = field(names::container(&name), own, state, sizing, window, cx);
        let wrong = wrong.map(|why| (names::field_problem(&name), why.into()));
        labeled(label, frame, wrong, window, cx)
    }
}

impl Filling for ProfileSheet {
    const WIDTH: Pixels = px(480.);
    fn has_footer(&self) -> bool {
        false
    }

    fn title(&self) -> SharedString {
        match self.id {
            Some(_) => "Edit terminal profile".into(),
            None => "Add terminal profile".into(),
        }
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let about = "Space-separated arguments passed to the command";
        let about = hint(names::PROFILE_ARGS_HINT, about, cx);
        let args = self.field(Part::Args, sizing, window, cx).child(about);
        let size = cx.theme().font_sizes.base;
        let problem = self.problem.clone().map(|why| {
            div()
                .named(names::PROFILE_PROBLEM)
                .text_size(size)
                .line_height(line(size, window))
                .text_color(WRONG)
                .child(why)
        });
        let cancel = TextButton::new(names::CANCEL_PROFILE, "Cancel", Look::Second)
            .disabled(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let label = if self.is_saving { "Saving..." } else { "Save" };
        let save = TextButton::new(names::SAVE_PROFILE, label, Look::Main)
            .disabled(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.save(cx))));
        let buttons = div().mt_2().flex().items_center().gap_2();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .pb_2()
            .child(self.field(Part::Name, sizing, window, cx))
            .child(self.field(Part::Command, sizing, window, cx))
            .child(args)
            .children(problem)
            .child(buttons.child(cancel.flex_1()).child(save.flex_1()))
    }

    fn may_close(&self) -> bool {
        !self.is_saving
    }
}
