//! What a person can change in the `paseo.json` of a project.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, Pixels, Role, Subscription, WeakEntity, Window,
    div, px,
};
use paseo_settings::project::{Draft, File, Prompt, Revision, SaveProblem, Script, ScriptId};
use paseo_ui::alert::{Alert, Kind as AlertKind, Size};
use paseo_ui::card::{Beside, card, line, rows, section_with, text_name};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::form::{area_in_card, lines_of};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Item, Menu, MenuEvent, Opens};
use paseo_ui::names::Named;
use paseo_ui::question::{Question, ask};
use paseo_ui::shell::Shell;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use serde_json::Value;

use crate::heading::{group, link};
use crate::names;
use crate::script_form::ScriptForm;

const HOOKS_PAGE: &str = "https://paseo.sh/docs/worktrees";
const HOOKS_MORE: &str =
    "See docs for more details and the environment variables available to these commands";

/// What the form needs done.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FormWish {
    /// This is the whole file, in place of the one with this revision.
    Save(Value, Option<Revision>),
    /// Reads the file again.
    Reload,
}

/// What a field changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Setup,
    Teardown,
    Prompt(Prompt),
}

impl Part {
    const ALL: [Self; 5] = [
        Self::Setup,
        Self::Teardown,
        Self::Prompt(Prompt::BranchName),
        Self::Prompt(Prompt::CommitMessage),
        Self::Prompt(Prompt::PullRequest),
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::Setup => "worktree-setup",
            Self::Teardown => "worktree-teardown",
            Self::Prompt(Prompt::BranchName) => "metadata-prompt-branch-name",
            Self::Prompt(Prompt::CommitMessage) => "metadata-prompt-commit-message",
            Self::Prompt(Prompt::PullRequest) => "metadata-prompt-pull-request",
        }
    }

    const fn title(self) -> &'static str {
        match self {
            Self::Setup => "Setup",
            Self::Teardown => "Teardown",
            Self::Prompt(Prompt::BranchName) => "Branch names",
            Self::Prompt(Prompt::CommitMessage) => "Commit messages",
            Self::Prompt(Prompt::PullRequest) => "Pull requests",
        }
    }

    /// What a screen reader calls the field.
    const fn spoken(self) -> &'static str {
        match self {
            Self::Setup => "Worktree setup commands",
            Self::Teardown => "Worktree teardown commands",
            Self::Prompt(_) => self.title(),
        }
    }

    const fn example(self) -> &'static str {
        match self {
            Self::Setup => "npm install",
            Self::Teardown => "docker compose down",
            Self::Prompt(Prompt::BranchName) => {
                "Prefix branches with feat/ or fix/, mb/ for personal branches"
            }
            Self::Prompt(Prompt::CommitMessage) => "Use Conventional Commits with a scope",
            Self::Prompt(Prompt::PullRequest) => {
                "Lead with a one-paragraph summary, include a Test plan section"
            }
        }
    }

    fn text(self, draft: &Draft) -> &str {
        match self {
            Self::Setup => &draft.setup.text,
            Self::Teardown => &draft.teardown.text,
            Self::Prompt(prompt) => draft.prompt(prompt),
        }
    }

    fn set(self, text: String, draft: &mut Draft) {
        match self {
            Self::Setup => draft.setup.text = text,
            Self::Teardown => draft.teardown.text = text,
            Self::Prompt(prompt) => draft.set_prompt(prompt, text),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScriptAct {
    Edit,
    Remove,
}

struct ScriptMenu {
    of: ScriptId,
    menu: Entity<Menu<ScriptAct>>,
    _heard: Subscription,
}

pub(crate) struct ProjectForm {
    shell: WeakEntity<Shell>,
    draft: Draft,
    revision: Option<Revision>,
    has_uncommitted_setup: bool,
    is_saving: bool,
    problem: Option<SaveProblem>,
    fields: [(Part, Entity<TextField>); 5],
    menus: Vec<ScriptMenu>,
    sizing: Sizing,
}

impl EventEmitter<FormWish> for ProjectForm {}

impl ProjectForm {
    pub(crate) fn new(
        file: &File,
        shell: WeakEntity<Shell>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = Draft::of(&file.config);
        let lines = lines_of(4, cx);
        let fields = Part::ALL.map(|part| {
            let field = cx.new(|cx| {
                let name = names::project_field(part.id());
                let field = TextField::new(name, part.spoken(), lines, window, cx);
                let mut field = field.clear_placeholder();
                field.set_placeholder(part.example(), cx);
                field.set_text(part.text(&draft), window, cx);
                field
            });
            cx.subscribe(&field, move |this, field, event, cx| match event {
                TextFieldEvent::Changed => {
                    let text = field.read(cx).text().to_owned();
                    part.set(text, &mut this.draft);
                }
                TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
                TextFieldEvent::Return | TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => {}
            })
            .detach();
            (part, field)
        });
        let ids: Vec<_> = draft.scripts().iter().map(|script| script.id).collect();
        let menus = ids.into_iter().map(|id| Self::menu(id, window, cx));
        let menus = menus.collect();
        Self {
            shell,
            draft,
            revision: file.revision,
            has_uncommitted_setup: file.has_uncommitted_setup,
            is_saving: false,
            problem: None,
            fields,
            menus,
            sizing: Sizing::Pointer,
        }
    }

    /// Whether this form is for that file. For another one, a new form is needed.
    pub(crate) fn is_for(&self, file: &File) -> bool {
        self.revision == file.revision
    }

    /// Takes what can change without the file.
    pub(crate) fn follow(&mut self, file: &File, sizing: Sizing) {
        self.has_uncommitted_setup = file.has_uncommitted_setup;
        self.sizing = sizing;
    }

    pub(crate) fn hear_saved(&mut self, problem: Option<SaveProblem>, cx: &mut Context<Self>) {
        self.is_saving = false;
        self.problem = problem;
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_saving || self.problem == Some(SaveProblem::Stale) {
            return;
        }
        self.is_saving = true;
        cx.emit(FormWish::Save(self.draft.apply(), self.revision));
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.problem = None;
        cx.emit(FormWish::Reload);
        cx.notify();
    }

    fn menu(id: ScriptId, window: &Window, cx: &mut Context<Self>) -> ScriptMenu {
        let name = names::select_menu(names::script(id).as_str());
        let menu = cx.new(|cx| {
            let mut menu = Menu::new(name, Opens::BelowAtEnd, cx).least_width(px(160.));
            menu.show(
                vec![
                    Item::new(names::edit_script(id), "Edit", ScriptAct::Edit).into(),
                    Item::new(names::remove_script(id), "Remove", ScriptAct::Remove)
                        .destructive()
                        .into(),
                ],
                cx,
            );
            menu
        });
        let heard = cx.subscribe_in(
            &menu,
            window,
            move |this, _, event, window, cx| match event {
                MenuEvent::Chosen(ScriptAct::Edit) => this.edit_script(id, window, cx),
                MenuEvent::Chosen(ScriptAct::Remove) => this.remove_script(id, window, cx),
                MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
            },
        );
        ScriptMenu {
            of: id,
            menu,
            _heard: heard,
        }
    }

    fn add_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.draft.add_script();
        self.menus.push(Self::menu(id, window, cx));
        self.edit_script(id, window, cx);
    }

    fn edit_script(&self, id: ScriptId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(script) = self.draft.script(id).cloned() else {
            return;
        };
        let own = cx.entity();
        let form = cx.new(|cx| ScriptForm::new(script, &own, window, cx));
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::SCRIPT_SHEET, form, window, cx);
        });
        cx.notify();
    }

    fn remove_script(&self, id: ScriptId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(script) = self.draft.script(id) else {
            return;
        };
        let name = match &*script.name {
            "" => "this script",
            name => name,
        };
        let question = Question::new("Remove script?", format!("Remove {name}?"), "Remove");
        let answer = ask(question, window, cx);
        cx.spawn(async move |form, cx| {
            if answer.await {
                let _ = form.update(cx, |form, cx| {
                    form.draft.remove_script(id);
                    form.forget_menus();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn take_script(&mut self, script: Script, cx: &mut Context<Self>) {
        if let Some(own) = self.draft.script_mut(script.id) {
            *own = script;
            cx.notify();
        }
    }

    pub(crate) fn leave_script(&mut self, id: ScriptId, cx: &mut Context<Self>) {
        self.draft.leave_script(id);
        self.forget_menus();
        cx.notify();
    }

    fn forget_menus(&mut self) {
        let draft = &self.draft;
        self.menus.retain(|own| draft.script(own.of).is_some());
    }

    /// A field in a card, with its title.
    fn part(&self, part: Part, window: &Window, cx: &Context<Self>) -> Div {
        let field = self.fields.iter().find(|(own, _)| *own == part);
        let (_, field) = field.expect("one for each");
        let theme = cx.theme();
        let name = names::container(&names::project_field(part.id()));
        let field = card(theme).child(area_in_card(name, field, window, cx));
        let warning = (part == Part::Setup && self.has_uncommitted_setup).then(|| {
            Alert::new(
                names::UNCOMMITTED_SETUP,
                (AlertKind::Warning, Size::Small),
                "Commit paseo.json changes",
                "New worktrees use the setup script from the base branch you select.",
            )
            .draw(window, cx)
        });
        let content = div()
            .flex()
            .flex_col()
            .gap_3()
            .children(warning)
            .child(field);
        let end = match part {
            Part::Setup | Part::Teardown => {
                let name = names::docs(part.id());
                Some(link(name, "Docs", HOOKS_PAGE, Some(HOOKS_MORE), window, cx))
            }
            Part::Prompt(_) => None,
        };
        let beside = Beside {
            end,
            ..Beside::default()
        };
        let is_last = matches!(part, Part::Teardown | Part::Prompt(Prompt::PullRequest));
        let section = section_with(part.title(), beside, content, theme, window)
            .when(is_last, |section| section.mb_0());
        div().child(section.named(names::project_part(part.id())))
    }

    fn hooks(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let info = "Commands that run when a worktree is created or torn down for this project";
        let beside = Beside {
            info: Some((names::info_of(&names::HOOKS), info)),
            ..Beside::default()
        };
        let parts = [Part::Setup, Part::Teardown].map(|part| self.part(part, window, cx));
        let parts = div().flex().flex_col().children(parts);
        group("Worktree lifecycle hooks", beside, parts, window, cx).named(names::HOOKS)
    }

    fn prompts(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let info = "Project-specific instructions injected into the AI prompts Paseo uses to generate metadata - use them to enforce your team's conventions like branch naming, commit style, or PR format";
        let beside = Beside {
            info: Some((names::info_of(&names::PROMPTS), info)),
            ..Beside::default()
        };
        let parts = Prompt::ALL.map(|prompt| self.part(Part::Prompt(prompt), window, cx));
        let parts = div().flex().flex_col().children(parts);
        group("Metadata generation", beside, parts, window, cx).named(names::PROMPTS)
    }

    fn scripts(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let add = div()
            .named(names::ADD_SCRIPT)
            .role(Role::Button)
            .aria_label("Add script")
            .child(
                Icon::Plus
                    .draw(icon::SM, Sizing::Pointer)
                    .text_color(theme.colors.foreground_muted),
            );
        let add = Control::new(names::ADD_SCRIPT, add, Ring::Around(radius::BASE)).on_click(
            Box::new(cx.listener(|this, _, window, cx| this.add_script(window, cx))),
        );
        let info = "Long-running services and one-off commands you can launch from any agent in this project";
        let beside = Beside {
            info: Some((names::info_of(&names::SCRIPTS), info)),
            end: Some(add.into_any_element()),
            ..Beside::default()
        };
        let scripts = self.draft.scripts();
        let list = if scripts.is_empty() {
            let size = theme.font_sizes.sm;
            let nothing = div()
                .named(text_name("No scripts yet."))
                .text_size(size)
                .line_height(line(size, window))
                .text_color(theme.colors.foreground_muted)
                .child("No scripts yet.");
            let least = match self.sizing {
                Sizing::Pointer => px(52.),
                Sizing::Touch => px(58.),
            };
            rows([div().p_4().min_h(least).child(nothing)], theme)
        } else {
            let own = scripts.iter().map(|script| self.script(script, window, cx));
            rows(own, theme)
        };
        let list = list.named(names::SCRIPT_LIST);
        group("Scripts", beside, list, window, cx).named(names::SCRIPTS)
    }

    fn script(&self, script: &Script, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        const AROUND: Pixels = px(4.);
        let theme = cx.theme();
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let id = script.id;
        let title = match &*script.name {
            "" => "Untitled script".to_owned(),
            name => name.to_owned(),
        };
        let hint = script.hint();
        let words = div()
            .id("words")
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .named(text_name(&title))
                    .truncate()
                    .text_size(base)
                    .line_height(line(base, window))
                    .text_color(theme.colors.foreground)
                    .child(title),
            )
            .child(
                div()
                    .named(text_name(&hint))
                    .mt_1()
                    .h(line(small, window))
                    .truncate()
                    .text_size(small)
                    .line_height(line(small, window))
                    .text_color(theme.colors.foreground_muted)
                    .child(hint),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.edit_script(id, window, cx)));
        let menu = self.menus.iter().find(|own| own.of == id);
        let menu = menu.map(|own| {
            let button = div()
                .named(names::script_menu(id))
                .role(Role::Button)
                .aria_label("Open script menu")
                .p(AROUND)
                .child(
                    Icon::EllipsisVertical
                        .draw(icon::SM, Sizing::Pointer)
                        .text_color(theme.colors.foreground_muted),
                );
            let toggled = own.menu.clone();
            let open: Press = Box::new(move |_, window, cx| {
                toggled.update(cx, |menu, cx| menu.toggle(window, cx));
            });
            let button = Control::new(names::script_menu(id), button, Ring::Around(radius::MD));
            div()
                .relative()
                .flex_none()
                .child(button.on_click(open))
                .child(own.menu.clone())
        });
        div()
            .named(names::script(id))
            .flex()
            .items_center()
            .justify_between()
            .p_4()
            .child(words)
            .children(menu)
    }

    /// Why it was not saved, and what can be done about it.
    fn problem(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let (name, title, text) = match self.problem? {
            SaveProblem::Stale => (
                names::STALE,
                "Config changed on disk",
                "Reload to fetch the latest paseo.json before saving.",
            ),
            SaveProblem::Failed => (
                names::NOT_SAVED,
                "Couldn't save paseo.json",
                "Try again, or reload the latest version from disk.",
            ),
            SaveProblem::Other => return None,
        };
        let button = |at, label, press: Press| -> AnyElement {
            let name = names::problem_action(&name, at);
            let button = TextButton::new(name, label, Look::Outlined);
            let button = button.draw(self.sizing, window, cx);
            button.on_click(press).into_any_element()
        };
        let reload: Press = Box::new(cx.listener(|this, _, _, cx| this.reload(cx)));
        let again: Press = Box::new(cx.listener(|this, _, _, cx| this.save(cx)));
        let actions = match self.problem? {
            SaveProblem::Failed => vec![button(0, "Try again", again), button(1, "Reload", reload)],
            SaveProblem::Stale | SaveProblem::Other => vec![button(0, "Reload", reload)],
        };
        let alert = Alert::new(name, (AlertKind::Error, Size::Small), title, text);
        Some(div().mt_3().child(alert.actions(actions).draw(window, cx)))
    }
}

impl Render for ProjectForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_stale = self.problem == Some(SaveProblem::Stale);
        let label = if self.is_saving { "Saving..." } else { "Save" };
        let save = TextButton::new(names::SAVE_PROJECT, label, Look::Main)
            .disabled(is_stale || !self.draft.can_save())
            .running(self.is_saving)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.save(cx))));
        div()
            .flex()
            .flex_col()
            .child(self.hooks(window, cx))
            .child(self.scripts(window, cx))
            .child(self.prompts(window, cx))
            .children(self.problem(window, cx))
            .child(div().mt_4().mb_8().flex().justify_end().child(save))
    }
}
