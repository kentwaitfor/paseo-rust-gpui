//! The menu "Labels" of a workspace, and the menu "Create label" in it.

use gpui::prelude::*;
use gpui::{App, Context, Entity, Keystroke, Subscription, Window};
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Entry, Item};
use paseo_ui::names::Name;
use paseo_ui::theme::{ActiveTheme, Theme, icon};
use paseo_workspaces::{
    Access, Assignment, Catalog, Choice, Choosing, Label, Outcome, Workspace, WorkspaceKey,
};

use super::ink;
use super::new::{FormEvent, NewLabelForm};
use crate::menu::MenuAction;
use crate::names;

/// What the menu of one workspace knows of its labels, from when it opens until it closes.
pub(crate) struct Labelling {
    pub(crate) workspace: WorkspaceKey,
    choosing: Choosing,
    form: Entity<NewLabelForm>,
    _heard: Subscription,
}

impl Labelling {
    /// `on_key` is told each key that is pressed where the user writes, and says whether it was for
    /// the menu.
    pub(crate) fn new<V: 'static>(
        workspace: WorkspaceKey,
        catalog: &Catalog,
        on_key: impl Fn(&Keystroke, &mut Window, &mut App) -> bool + 'static,
        hear: impl Fn(&mut V, &FormEvent, &mut Context<V>) + 'static,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        let is_offline = is_offline(catalog);
        let form = cx.new(|cx| NewLabelForm::new(is_offline, on_key, window, cx));
        Self {
            workspace,
            choosing: Choosing::default(),
            _heard: cx.subscribe(&form, move |view, _, event, cx| hear(view, event, cx)),
            form,
        }
    }

    pub(crate) fn follow(&self, catalog: &Catalog, cx: &mut App) {
        self.form
            .update(cx, |form, cx| form.follow(is_offline(catalog), cx));
    }

    /// Nothing is written there yet, and the keyboard goes there.
    pub(crate) fn start_form(&self, window: &mut Window, cx: &mut App) {
        self.form.update(cx, |form, cx| {
            form.clear(window, cx);
            form.focus(window, cx);
        });
    }

    pub(crate) fn toggle(&mut self, choice: &Choice) -> Option<Assignment> {
        self.choosing.toggle(choice)
    }

    pub(crate) fn submit(&self, cx: &mut App) -> Option<Assignment> {
        self.form.update(cx, NewLabelForm::submit)
    }

    /// True if a new label is made.
    pub(crate) fn settle(&mut self, own: &Assignment, outcome: Outcome, cx: &mut App) -> bool {
        if own.is_new {
            let settle = |form: &mut NewLabelForm, cx: &mut Context<NewLabelForm>| {
                form.settle(&own.label, outcome, cx)
            };
            return self.form.update(cx, settle);
        }
        self.choosing.settle(&own.label, outcome);
        false
    }

    pub(crate) fn forget_problem(&mut self) {
        self.choosing.forget_problem();
    }
}

fn is_offline(catalog: &Catalog) -> bool {
    !matches!(catalog.access, Access::Online { .. })
}

/// The item that opens the labels of a workspace.
pub(crate) fn entry(
    own: &Workspace,
    labelling: Option<&Labelling>,
    catalog: &Catalog,
    cx: &App,
) -> Entry<MenuAction> {
    let labelling = labelling.filter(|labelling| labelling.workspace == own.key);
    let entries = labelling.map(|labelling| labels(own, labelling, catalog, cx));
    Item::submenu(
        names::menu_item("labels", &own.key),
        "Labels",
        entries.unwrap_or_default(),
    )
    .icon_of(Icon::Tag, icon::SM)
    .into()
}

fn labels(
    own: &Workspace,
    labelling: &Labelling,
    catalog: &Catalog,
    cx: &App,
) -> Vec<Entry<MenuAction>> {
    let choices = labelling.choosing.choices(catalog, &own.labels);
    let mut entries: Vec<_> = choices
        .into_iter()
        .map(|choice| self::choice(choice, cx.theme()))
        .collect();
    if !entries.is_empty() {
        entries.push(Entry::Separator);
    }
    let create = Item::submenu(names::CREATE_LABEL, "Create label", new(labelling, cx));
    let create = create.icon_of(Icon::Plus, icon::SM).only_by_press();
    entries.push(create.disabled(is_offline(catalog)).into());
    let has_failed = catalog.access == Access::Online { has_failed: true };
    let problem = labelling.choosing.problem().map(str::to_owned);
    let problem = problem.or_else(|| has_failed.then(|| "Unable to load labels".into()));
    entries.extend(problem.map(|problem| Entry::Problem(names::LABEL_PROBLEM, problem.into())));
    if catalog.access == Access::Unsupported {
        let hint = "Update this host to use labels.";
        entries.push(Entry::Hint(hint.into(), None));
    }
    entries
}

fn choice(choice: Choice, theme: &Theme) -> Entry<MenuAction> {
    let Label { name, color } = &choice.label;
    let label = name.as_str().to_owned();
    let (row, dot) = (names::label_choice(name), ink(*color, theme));
    let (is_assigned, is_pending) = (choice.is_assigned, choice.is_pending);
    let item = Item::new(row, label.clone(), MenuAction::Label(choice));
    let item = item.colored(dot).chosen(is_assigned).stays_open();
    match is_pending {
        true => item.pending(label).into(),
        false => item.into(),
    }
}

fn new(labelling: &Labelling, cx: &App) -> Vec<Entry<MenuAction>> {
    let form = labelling.form.read(cx);
    let create = Item::new(names::SUBMIT_LABEL, "Create", MenuAction::CreateLabel);
    let create = create
        .stays_open()
        .disabled(form.is_offline || !form.new.has_name());
    let create = match form.new.is_pending() {
        true => create.pending("Creating…"),
        false => create,
    };
    let problem = form.new.problem().map(str::to_owned);
    let mut entries = vec![
        Entry::Content(labelling.form.clone().into()),
        Entry::Separator,
        create.into(),
    ];
    entries.extend(problem.map(|problem| Entry::Problem(names::LABEL_PROBLEM, problem.into())));
    entries
}

/// Whether the item with this name opens the menu that makes a label.
pub(crate) fn opens_form(name: &Name) -> bool {
    *name == names::CREATE_LABEL
}
