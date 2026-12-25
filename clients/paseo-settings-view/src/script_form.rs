//! The form for one script of a project. What a person types is in the draft at once, as in Paseo:
//! "Cancel" only takes away a new script with nothing in it.

use gpui::prelude::*;
use gpui::{
    Context, Entity, EventEmitter, FontWeight, SharedString, Subscription, WeakEntity, Window, div,
    px,
};
use paseo_settings::project::{Script, ScriptId};
use paseo_ui::card::{line, text_name};
use paseo_ui::form::{State, area, field, labeled, lines_of};
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::switch::switch;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;

use crate::names;
use crate::project_form::ProjectForm;

pub(crate) struct ScriptForm {
    id: ScriptId,
    form: WeakEntity<ProjectForm>,
    /// As the draft has it.
    script: Script,
    name: Typed,
    command: Typed,
    _gone: Subscription,
}

struct Typed {
    field: Entity<TextField>,
    /// What is wrong with it is shown only after the person was there.
    was_left: bool,
    _heard: Subscription,
}

#[derive(Debug, Clone, Copy)]
enum Part {
    Name,
    Command,
}

impl EventEmitter<Done> for ScriptForm {}

impl ScriptForm {
    pub(crate) fn new(
        script: Script,
        form: &Entity<ProjectForm>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let lines = lines_of(4, cx);
        let name = (names::SCRIPT_NAME, "Script name", Kind::Line, "dev");
        let command = (
            names::SCRIPT_COMMAND,
            "Script command",
            lines,
            "npm run dev",
        );
        let id = script.id;
        let left = form.downgrade();
        Self {
            id,
            form: form.downgrade(),
            name: Self::typed(Part::Name, name, &script.name, window, cx),
            command: Self::typed(Part::Command, command, &script.command.text, window, cx),
            script,
            // However the sheet closes.
            _gone: cx.on_release(move |_, cx| {
                let _ = left.update(cx, |form, cx| form.leave_script(id, cx));
            }),
        }
    }

    fn typed(
        part: Part,
        (name, label, kind, example): (Name, &'static str, Kind, &'static str),
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Typed {
        let field = cx.new(|cx| {
            let field = TextField::new(name, label, kind, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder(example, cx);
            field.set_text(text, window, cx);
            field
        });
        let heard = cx.subscribe_in(&field, window, move |this, field, event, window, cx| {
            match event {
                TextFieldEvent::Changed => {
                    let text = field.read(cx).text().to_owned();
                    this.change(
                        |script| match part {
                            Part::Name => script.name = text,
                            Part::Command => script.command.text = text,
                        },
                        cx,
                    );
                }
                TextFieldEvent::Return => window.blur(cx),
                TextFieldEvent::Blurred => match part {
                    Part::Name => this.name.was_left = true,
                    Part::Command => this.command.was_left = true,
                },
                TextFieldEvent::Focused => {}
                TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => return,
            }
            cx.notify();
        });
        Typed {
            field,
            was_left: false,
            _heard: heard,
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Script), cx: &mut Context<Self>) {
        change(&mut self.script);
        let script = self.script.clone();
        let _ = self
            .form
            .update(cx, |form, cx| form.take_script(script, cx));
        cx.notify();
    }

    fn cancel(&self, cx: &mut Context<Self>) {
        let id = self.id;
        let _ = self.form.update(cx, |form, cx| form.leave_script(id, cx));
        cx.emit(Done);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.script.lacks_name() || self.script.lacks_command() {
            self.name.was_left = true;
            self.command.was_left = true;
            cx.notify();
        } else {
            cx.emit(Done);
        }
    }

    fn service(
        &self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        const LABEL: &str = "Run as a service";
        const HINT: &str = "Paseo supervises the process and assigns a port via $PASEO_PORT";
        let is_service = self.script.is_service();
        let turn = cx.listener(move |this, _, _, cx| {
            this.change(|script| script.set_service(!is_service), cx);
        });
        let turn = Some(Box::new(turn) as _);
        let switch = switch(
            names::SCRIPT_SERVICE,
            LABEL,
            is_service,
            turn,
            sizing,
            window,
            cx,
        );
        let theme = cx.theme();
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let label = div()
            .named(text_name(LABEL))
            .text_size(base)
            .line_height(line(base, window))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.colors.foreground)
            .child(LABEL);
        let hint = div()
            .named(text_name(HINT))
            .mt_1()
            .text_size(small)
            .line_height(line(small, window))
            .text_color(theme.colors.foreground_muted)
            .child(HINT);
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().flex_1().min_w_0().child(label).child(hint))
            .child(div().flex_none().child(switch))
    }
}

impl Filling for ScriptForm {
    fn has_footer(&self) -> bool {
        false
    }
    const WIDTH: gpui::Pixels = px(560.);

    fn title(&self) -> SharedString {
        if self.script.name.is_empty() {
            "New script".into()
        } else {
            format!("Edit {}", self.script.name).into()
        }
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let problem = |typed: &Typed, lacks: bool, name: Name, text: &'static str| {
            (typed.was_left && lacks).then(|| (names::field_problem(&name), text.into()))
        };
        let state = |problem: &Option<_>| match problem {
            Some(_) => State::Wrong,
            None => State::Usual,
        };
        let lacks = self.script.lacks_name();
        let wrong = problem(&self.name, lacks, names::SCRIPT_NAME, "Name is required");
        let around = names::container(&names::SCRIPT_NAME);
        let own = state(&wrong);
        let name = field(around, &self.name.field, own, sizing, window, cx);
        let name = labeled("Name", name, wrong, window, cx);

        let lacks = self.script.lacks_command();
        let text = "Command is required";
        let wrong = problem(&self.command, lacks, names::SCRIPT_COMMAND, text);
        let around = names::container(&names::SCRIPT_COMMAND);
        let own = state(&wrong);
        // Paseo asks for the font of code here and doesn't get it.
        let command = area(around, &self.command.field, own, sizing, window, cx);
        let command = labeled("Command", command, wrong, window, cx);

        let service = self.service(sizing, window, cx);
        let cancel = TextButton::new(names::SCRIPT_CANCEL, "Cancel", Look::Bare);
        let cancel = cancel.draw(sizing, window, cx);
        let cancel = cancel.on_click(Box::new(cx.listener(|this, _, _, cx| this.cancel(cx))));
        let save = TextButton::new(names::SCRIPT_SAVE, "Save", Look::Main);
        let save = save.draw(sizing, window, cx);
        let save = save.on_click(Box::new(cx.listener(|this, _, _, cx| this.save(cx))));
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(name)
            .child(command)
            .child(service)
            .child(
                div()
                    .mt_2()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(cancel)
                    .child(save),
            )
    }
}
