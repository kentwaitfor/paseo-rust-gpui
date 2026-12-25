//! What the agents of a host are told and given: a prompt, the tools of Paseo and its skills.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, SharedString, Task, WeakEntity, Window, div};
use paseo_settings::host::{Change, HostSettings, Phase, ToolGroup};
use paseo_settings::skills::{Saved, Selection, Skills};
use paseo_ui::card::{
    Folding, Hint, Room, card, folding_row, line, nested_row, row, rows, section, text_name,
};
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::shell::Shell;
use paseo_ui::switch::{small_switch, switch};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;

use crate::names;
use crate::prompt_sheet::PromptSheet;
use crate::skills::SkillsCard;

/// Hears how far an update is.
pub type Tell = Rc<dyn Fn(Phase, &mut App)>;

/// Reaches a daemon to change its settings. An error is what a person reads.
pub trait HostStore {
    fn change(&self, change: Change, cx: &App) -> Task<Result<(), String>>;

    /// Ends once another process of the daemon answers, which can take minutes.
    fn restart(&self, closes_terminals: bool, cx: &App) -> Task<Result<(), String>>;

    /// Ends with the version that runs then. `tell` hears how far it is.
    fn update(&self, tell: Tell, cx: &App) -> Task<Result<String, String>>;

    /// Lets the daemon look again how a provider is. What it finds comes with the providers.
    fn look_again(&self, provider: &str, cx: &App) -> Task<Result<(), String>>;

    fn skills(&self, cx: &App) -> Task<Result<Skills, String>>;

    /// Installs and updates what is selected.
    fn install_skills(&self, cx: &App) -> Task<Result<Skills, String>>;

    fn uninstall_skills(&self, cx: &App) -> Task<Result<Skills, String>>;

    /// `agreed` are the skills that somebody agreed to delete.
    fn select_skills(
        &self,
        selection: Selection,
        agreed: Vec<String>,
        cx: &App,
    ) -> Task<Result<Saved, String>>;
}

/// The page with all three.
pub(crate) struct ToolsPage {
    shell: WeakEntity<Shell>,
    store: Option<Rc<dyn HostStore>>,
    settings: HostSettings,
    is_online: bool,
    shows_groups: bool,
    /// The change of a switch that is on its way.
    changing: Option<Task<()>>,
    /// Why the last one failed.
    problem: Option<SharedString>,
    skills: Entity<SkillsCard>,
    sizing: Sizing,
}

impl ToolsPage {
    pub(crate) fn new(shell: &Entity<Shell>, cx: &mut Context<Self>) -> Self {
        Self {
            shell: shell.downgrade(),
            store: None,
            settings: HostSettings::default(),
            is_online: false,
            shows_groups: false,
            changing: None,
            problem: None,
            skills: cx.new(|_| SkillsCard::new(shell)),
            sizing: Sizing::Pointer,
        }
    }

    /// For another host.
    pub(crate) fn set_store(&mut self, store: Option<Rc<dyn HostStore>>, cx: &mut Context<Self>) {
        self.skills
            .update(cx, |skills, cx| skills.set_store(store.clone(), cx));
        self.store = store;
        self.settings = HostSettings::default();
        self.changing = None;
        self.problem = None;
        cx.notify();
    }

    pub(crate) fn set_settings(&mut self, settings: HostSettings, cx: &mut Context<Self>) {
        if self.settings != settings {
            self.settings = settings;
            cx.notify();
        }
    }

    pub(crate) fn set_online(&mut self, is_online: bool, has_skills: bool, cx: &mut Context<Self>) {
        self.is_online = is_online;
        self.skills.update(cx, |skills, cx| {
            skills.set_online(is_online, has_skills, cx)
        });
        cx.notify();
    }

    /// The person comes to the page, or leaves it.
    pub(crate) fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if !is_shown {
            self.shows_groups = false;
            self.problem = None;
        }
        self.skills
            .update(cx, |skills, cx| skills.set_shown(is_shown, cx));
    }

    /// Call it before each time it is drawn.
    pub(crate) fn fit(&mut self, sizing: Sizing, cx: &mut Context<Self>) {
        self.sizing = sizing;
        self.skills.update(cx, |skills, _| skills.fit(sizing));
    }

    fn change(&mut self, change: Change, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        let changed = store.change(change, cx);
        self.problem = None;
        self.changing = Some(cx.spawn(async move |page, cx| {
            let changed = changed.await;
            let _ = page.update(cx, |page, cx| {
                page.problem = changed.err().map(Into::into);
                if let Some(done) = page.changing.take() {
                    done.detach();
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn edit_prompt(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let before = self.settings.system_prompt.clone();
        let sheet = cx.new(|cx| PromptSheet::new(before, store, window, cx));
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::PROMPT_SHEET, sheet, window, cx);
        });
    }

    fn prompt(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let edit = TextButton::new(names::EDIT_PROMPT, "Edit", Look::Outlined)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, window, cx| {
                this.edit_prompt(window, cx);
            })));
        let row = row(
            (
                "System prompt".into(),
                Some("Adds a system prompt to all agents".into()),
            ),
            (edit.into_any_element(), Room::Own),
            self.sizing,
            theme,
            window,
        );
        let row = row.named(names::PROMPT_ROW);
        section("Instructions", rows([row], theme), theme, window)
    }

    fn group(&self, group: ToolGroup, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tools = self.settings.tools;
        let is_on = tools.is_group_on(group);
        let may_turn = tools.is_on && self.changing.is_none();
        let turn = cx.listener(move |this, _, _, cx| {
            this.change(Change::ToolGroup(group, !is_on), cx);
        });
        let (title, hint) = texts(group);
        let control = small_switch(
            names::tool_group_switch(group),
            title,
            is_on,
            may_turn.then(|| Box::new(turn) as _),
            self.sizing,
            window,
            cx,
        );
        nested_row(
            (title.into(), Some(hint.into())),
            control.into_any_element(),
            self.sizing,
            cx.theme(),
            window,
        )
        .named(names::tool_group(group))
        .when(!tools.is_on, |row| row.opacity(0.5))
        .into_any_element()
    }

    fn tools(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const TITLE: &str = "Enable tools";
        let tools = self.settings.tools;
        let hint = "Let Paseo and plugins give tools to agents.";
        let hint = match &self.problem {
            Some(problem) => Hint::Wrong(problem.clone()),
            None if self.changing.is_some() => Hint::Busy(hint.into()),
            None => Hint::Usual(hint.into()),
        };
        let turn = cx.listener(move |this, _, _, cx| {
            this.change(Change::Tools(!tools.is_on), cx);
        });
        let may_turn = self.changing.is_none();
        let control = switch(
            names::TOOLS_SWITCH,
            TITLE,
            tools.is_on,
            may_turn.then(|| Box::new(turn) as _),
            self.sizing,
            window,
            cx,
        );
        let nested = self.shows_groups.then(|| {
            let groups = tools.groups().map(|group| self.group(group, window, cx));
            let mut nested: Vec<_> = groups.collect();
            let theme = cx.theme();
            let size = theme.font_sizes.sm;
            let note = if tools.has_groups {
                "Tools added by plugins also follow Enable tools"
            } else {
                "Update this host to configure individual tool groups"
            };
            let note = div()
                .named(text_name(note))
                .px_4()
                .py_2()
                .text_size(size)
                .line_height(line(size, window))
                .text_color(theme.colors.foreground_muted)
                .child(note);
            nested.push(note.into_any_element());
            nested
        });
        let fold = cx.listener(|this, _, _, cx| {
            this.shows_groups = !this.shows_groups;
            cx.notify();
        });
        let row = Folding {
            name: names::TOOLS_ROW,
            title: TITLE.into(),
            hint,
            control: control.into_any_element(),
            nested,
            turn: Box::new(fold),
        };
        let theme = cx.theme();
        let row = folding_row(row, self.sizing, theme, window);
        let card = rows([row], theme).named(names::TOOLS_CARD);
        section("Agent tools", card, theme, window)
    }
}

const fn texts(group: ToolGroup) -> (&'static str, &'static str) {
    match group {
        ToolGroup::Orchestration => (
            "Orchestration",
            "Manage workspaces, agents, terminals, and scripts",
        ),
        ToolGroup::Schedules => ("Schedules", "Create and manage schedules and heartbeats"),
        ToolGroup::ChangeRequests => (
            "PR watching",
            "Watch pull requests and merge requests for updates",
        ),
        ToolGroup::Browser => (
            "Browser",
            "Control Paseo browser tabs, including logged-in state. Enable only for agents you trust.",
        ),
    }
}

/// In place of what only a connected host shows.
pub(crate) fn unavailable(text: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
    let text = text.into();
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    card(theme).p_4().flex().justify_center().child(
        div()
            .named(text_name(&text))
            .text_size(size)
            .line_height(line(size, window))
            .text_color(theme.colors.foreground_muted)
            .child(text),
    )
}

impl Render for ToolsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().flex().flex_col();
        let page = if self.is_online {
            page.child(self.prompt(window, cx))
                .child(self.tools(window, cx))
        } else {
            page.child(unavailable(
                "Connect to this host to manage agents",
                window,
                cx,
            ))
        };
        page.child(self.skills.clone())
    }
}
