//! What a person sets for a new workspace: its project, the daemon, where its agents work, and what a
//! new worktree starts from. In a narrow window the fields are below each other.

pub(crate) mod field;
pub(crate) mod hosts;
mod launch;
pub mod names;
mod toolbar;

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, Pixels, SharedString, Subscription, Task,
    Window, div, px,
};
use jiff::Zoned;
use paseo_protocol::CheckoutWorktree;
use paseo_shortcuts as shortcuts;
use paseo_ui::control::{Control, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Menu, MenuEvent};
use paseo_ui::names::{Name, Named};
use paseo_ui::picker::{self, Finds, Opens, Picker, PickerEvent, Searched, choice_button};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::{ActiveTheme, Theme, icon};
use paseo_workspaces::ProjectKey;
use paseo_workspaces::new_workspace::{
    Action, Base, BaseId, Bases, Candidate, Choice, Existing, Isolation, Kind, Place, Target,
    branch_name, existing, holder, number_of, without_home,
};

use self::field::Field;
pub use self::hosts::{Daemon, Link, Way};
pub use self::launch::{Launches, Program};
use self::toolbar::Toolbar;
use crate::ago::ago;
use crate::mark;
use crate::sizes::Sizes;

/// How long after the last letter the daemon is asked.
const PAUSE: Duration = Duration::from_millis(180);

type Row<T> = picker::Choice<T>;

/// All that the fields show.
#[derive(Debug, Clone, PartialEq)]
pub struct Fields {
    /// Those that can have one more workspace.
    pub projects: Vec<Candidate>,
    pub choice: Choice,
    pub has_no_project: bool,
    /// The ID of the one that makes it.
    pub host: String,
    pub hosts: Vec<Daemon>,
    pub place: Place,
    /// Whether the project can have worktrees.
    pub makes_worktrees: bool,
    /// All of its repository.
    pub worktrees: Vec<CheckoutWorktree>,
    /// `None` where nothing starts from it.
    pub base: Option<BaseField>,
    pub launch: Launches,
    /// The workspace is on its way.
    pub is_locked: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BaseField {
    pub bases: Bases,
    pub for_branch: Action,
    pub for_change: Action,
    /// Whether the user can choose these two.
    pub chooses_action: bool,
    /// There, they are called merge requests.
    pub is_gitlab: bool,
    /// The daemon has not told of any branch yet.
    pub is_loading: bool,
    pub seeks_branches: bool,
    pub seeks_changes: bool,
}

impl BaseField {
    const fn action(&self, kind: Kind) -> Action {
        match kind {
            Kind::Branch => self.for_branch,
            Kind::Change => self.for_change,
        }
    }

    fn kind(&self) -> Kind {
        self.bases.chosen().map_or(Kind::Branch, Base::kind)
    }
}

/// What the user wants.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldsEvent {
    Project(ProjectKey),
    NoProject,
    AddProject,
    Host(String),
    AddHost,
    Isolation(Isolation),
    /// To work in the worktree at this path.
    Existing(String),
    Base(Box<Base>),
    /// What happens with a base of this kind.
    Action(Kind, Action),
    /// Bases with this text are needed now. `None` as soon as nobody looks at them any more.
    Seek(Option<String>),
    Launch(Target),
    /// To change the profiles for terminals.
    ManageProfiles,
    /// A list has closed, and the keyboard can go back to the message.
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Local,
    NewWorktree,
    Existing,
}

pub struct FieldsView {
    shown: Fields,
    clock: Rc<dyn Fn(&App) -> Zoned>,
    projects: Entity<Picker<Option<ProjectKey>>>,
    hosts: Entity<Picker<hosts::Pick>>,
    places: Entity<Picker<Spot>>,
    worktrees: Entity<Picker<String>>,
    bases: Entity<Picker<BaseId>>,
    launches: Entity<Menu<launch::Pick>>,
    /// Which bases the list shows.
    kind: Kind,
    _seek: Option<Task<()>>,
    _heard: [Subscription; 7],
}

impl EventEmitter<FieldsEvent> for FieldsView {}

impl FieldsView {
    /// `clock` tells the time where the user is.
    pub fn new(
        shown: Fields,
        clock: impl Fn(&App) -> Zoned + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let own = cx.weak_entity();
        let projects = {
            let footer = cx.new(|_| AddProject(own.clone()));
            let view = own.clone();
            cx.new(|cx| {
                let picker = Picker::new(names::PROJECTS, "Project", Opens::Below, cx)
                    .least_width(px(360.))
                    .search("Search projects", Finds::BestFirst)
                    .nothing_found("No projects available.")
                    .draw_icons_with(move |choice: &Row<Option<ProjectKey>>, _, cx| {
                        let key = choice.value.as_ref();
                        let view = view.upgrade()?;
                        let shown = &view.read(cx).shown;
                        let of = |key: &ProjectKey| {
                            shown.projects.iter().find(|project| project.key == *key)
                        };
                        Some(project_icon(key.and_then(of), &shown.host, cx.theme()))
                    });
                let mut picker = picker;
                picker.set_footer(Some(footer.into()), cx);
                picker
            })
        };
        let hosts = {
            let view = own.clone();
            cx.new(|cx| {
                Picker::new(names::HOSTS, "Host", Opens::Below, cx)
                    .least_width(px(320.))
                    .draw_with(move |choice, look, window, cx| {
                        let Some(view) = view.upgrade() else {
                            return div().into_any_element();
                        };
                        let hosts = &view.read(cx).shown.hosts;
                        hosts::draw(choice, look, hosts, window, cx)
                    })
            })
        };
        let places = cx.new(|cx| {
            Picker::new(names::PLACES, "Isolation", Opens::Below, cx).least_width(px(280.))
        });
        let worktrees = cx.new(|cx| {
            Picker::<String>::new(names::WORKTREES, "Worktree", Opens::Below, cx)
                .least_width(px(360.))
                .search("Search worktrees", Finds::BestFirst)
                .nothing_found("No matching worktrees.")
        });
        let bases = {
            let toolbar = cx.new(|_| Toolbar::new(own.clone()));
            cx.new(|cx| {
                Picker::new(names::BASES, "Start from", Opens::Below, cx)
                    .least_width(px(440.))
                    .height(px(400.))
                    .search("Search branches", Finds::BestFirst)
                    .toolbar(toolbar)
                    .draw_icons_with(move |choice: &Row<BaseId>, _, cx| {
                        let view = own.upgrade()?;
                        let base = view.read(cx).shown.base.as_ref()?;
                        Some(base_icon(base.bases.get(&choice.value)?, cx.theme()))
                    })
            })
        };
        let launches = launch::menu(cx);
        let heard = [
            cx.subscribe(&projects, |own, _, event, cx| match event {
                PickerEvent::Picked(Some(key)) => own.want(FieldsEvent::Project(key.clone()), cx),
                PickerEvent::Picked(None) => own.want(FieldsEvent::NoProject, cx),
                PickerEvent::Opened | PickerEvent::Closed => own.turned(event, cx),
            }),
            cx.subscribe(&hosts, |own, _, event, cx| match event {
                PickerEvent::Picked(hosts::Pick::Host(id)) => {
                    own.want(FieldsEvent::Host(id.clone()), cx);
                }
                PickerEvent::Picked(hosts::Pick::Add) => own.want(FieldsEvent::AddHost, cx),
                PickerEvent::Opened | PickerEvent::Closed => own.turned(event, cx),
            }),
            cx.subscribe(&places, |own, _, event, cx| match event {
                PickerEvent::Picked(spot) => own.go(*spot, cx),
                PickerEvent::Opened | PickerEvent::Closed => own.turned(event, cx),
            }),
            cx.subscribe(&worktrees, |own, _, event, cx| match event {
                PickerEvent::Picked(path) => own.want(FieldsEvent::Existing(path.clone()), cx),
                PickerEvent::Opened | PickerEvent::Closed => own.turned(event, cx),
            }),
            cx.subscribe(&bases, Self::hear_bases),
            cx.subscribe(&bases, |own, _, Searched(text), cx| {
                let text = text.clone();
                own._seek = Some(cx.spawn(async move |own, cx| {
                    cx.background_executor().timer(PAUSE).await;
                    let ask = |_: &mut Self, cx: &mut Context<Self>| {
                        cx.emit(FieldsEvent::Seek(Some(text)));
                    };
                    let _ = own.update(cx, ask);
                }));
            }),
            cx.subscribe(&launches, |own, _, event, cx| match event {
                MenuEvent::Chosen(launch::Pick::Launch(target)) => {
                    own.want(FieldsEvent::Launch(target.clone()), cx);
                }
                MenuEvent::Chosen(launch::Pick::Manage) => {
                    own.want(FieldsEvent::ManageProfiles, cx);
                }
                MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
            }),
        ];
        let own = Self {
            shown,
            clock: Rc::new(clock),
            projects,
            hosts,
            places,
            worktrees,
            bases,
            launches,
            kind: Kind::Branch,
            _seek: None,
            _heard: heard,
        };
        own.fill(cx);
        own
    }

    pub fn show(&mut self, shown: Fields, cx: &mut Context<Self>) {
        if self.shown != shown {
            self.shown = shown;
            self.fill(cx);
            cx.notify();
        }
    }

    /// Lets the user choose a project, as the keys for a new workspace do here.
    pub fn choose_project(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shown.is_locked {
            self.projects
                .update(cx, |projects, cx| projects.open(window, cx));
        }
    }

    fn want(&self, event: FieldsEvent, cx: &mut Context<Self>) {
        if !self.shown.is_locked {
            cx.emit(event);
        }
    }

    fn turned<T>(&self, event: &PickerEvent<T>, cx: &mut Context<Self>) {
        match event {
            PickerEvent::Opened => self.fill(cx),
            PickerEvent::Closed => cx.emit(FieldsEvent::Done),
            PickerEvent::Picked(_) => {}
        }
        cx.notify();
    }

    fn hear_bases(
        &mut self,
        _: Entity<Picker<BaseId>>,
        event: &PickerEvent<BaseId>,
        cx: &mut Context<Self>,
    ) {
        match event {
            PickerEvent::Opened => {
                // The list with what is chosen now.
                let kind = self.shown.base.as_ref().map(BaseField::kind);
                self.kind = kind.unwrap_or(Kind::Branch);
                cx.emit(FieldsEvent::Seek(Some(String::new())));
            }
            PickerEvent::Picked(id) => {
                let base = self.shown.base.as_ref();
                if let Some(base) = base.and_then(|base| base.bases.get(id)) {
                    self.want(FieldsEvent::Base(Box::new(base.clone())), cx);
                }
            }
            PickerEvent::Closed => {
                self._seek = None;
                cx.emit(FieldsEvent::Seek(None));
            }
        }
        self.turned(event, cx);
    }

    fn show_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        self.kind = kind;
        self.fill_bases(cx);
        cx.notify();
    }

    fn go(&self, spot: Spot, cx: &mut Context<Self>) {
        let event = match spot {
            Spot::Local => FieldsEvent::Isolation(Isolation::Local),
            Spot::NewWorktree => FieldsEvent::Isolation(Isolation::Worktree),
            Spot::Existing => {
                // People most likely go back to the newest one.
                let newest = existing(&self.shown.worktrees).into_iter().next();
                match (&self.shown.place, newest) {
                    (Place::Existing(path), _) => FieldsEvent::Existing(path.clone()),
                    (_, Some(newest)) => FieldsEvent::Existing(newest.path),
                    (_, None) => return,
                }
            }
        };
        self.want(event, cx);
    }

    fn fill(&self, cx: &mut Context<Self>) {
        self.fill_projects(cx);
        self.fill_hosts(cx);
        self.fill_places(cx);
        self.fill_worktrees(cx);
        self.fill_bases(cx);
        let launches = self.shown.launch.entries();
        self.launches.update(cx, |menu, cx| menu.show(launches, cx));
    }

    fn fill_projects(&self, cx: &mut Context<Self>) {
        let shown = &self.shown;
        let none = shown.has_no_project.then(|| {
            let none = Row::new(None, "No project").pinned();
            none.named(names::NO_PROJECT)
        });
        let projects = shown.projects.iter().map(|project| {
            Row::new(Some(project.key.clone()), project.name.clone())
                .description(project.folder.clone())
                .named(names::project(&project.key))
        });
        let choices = none.into_iter().chain(projects).collect();
        let chosen = match &shown.choice {
            Choice::Project(project) | Choice::Gone(project) => Some(Some(project.key.clone())),
            Choice::NoProject => Some(None),
            Choice::Nothing => None,
        };
        self.projects
            .update(cx, |picker, cx| picker.show(choices, chosen, cx));
    }

    fn fill_hosts(&self, cx: &mut Context<Self>) {
        let hosts = self.shown.hosts.iter().map(|host| {
            let pick = hosts::Pick::Host(host.id.clone());
            Row::new(pick, host.label.clone()).named(names::host(&host.id))
        });
        let add = Row::new(hosts::Pick::Add, "Add host").named(names::ADD_HOST);
        let choices = hosts.chain([add]).collect();
        let chosen = Some(hosts::Pick::Host(self.shown.host.clone()));
        self.hosts
            .update(cx, |picker, cx| picker.show(choices, chosen, cx));
    }

    fn fill_places(&self, cx: &mut Context<Self>) {
        let shown = &self.shown;
        let row = |spot| Row::new(spot, label_of(spot)).quiet_icon(icon_of(spot));
        let local = row(Spot::Local).named(names::LOCAL);
        let local = match &shown.choice {
            Choice::Project(project) => local.description(without_home(&project.folder)),
            Choice::Gone(_) | Choice::NoProject | Choice::Nothing => local,
        };
        let new = row(Spot::NewWorktree).named(names::NEW_WORKTREE);
        let old = row(Spot::Existing).named(names::EXISTING_WORKTREE);
        let has_any = shown.worktrees.iter().any(|own| !own.contains_cwd);
        let new = shown.makes_worktrees.then_some(new);
        let old = (shown.makes_worktrees && has_any).then_some(old);
        let choices = [local].into_iter().chain(new).chain(old).collect();
        let chosen = Some(self.spot());
        self.places
            .update(cx, |picker, cx| picker.show(choices, chosen, cx));
    }

    fn fill_worktrees(&self, cx: &mut Context<Self>) {
        let now = (self.clock)(cx);
        let row = |own: Existing| {
            let age = own.created.map(|time| ago(time, &now).0);
            Row::new(own.path, own.name.clone())
                .quiet_icon(Icon::GitBranch)
                .note(age.unwrap_or_default())
                .named(names::worktree(&own.name))
        };
        let choices = existing(&self.shown.worktrees).into_iter().map(row);
        let choices = choices.collect();
        let chosen = match &self.shown.place {
            Place::Existing(path) => Some(path.clone()),
            Place::Local | Place::NewWorktree => None,
        };
        self.worktrees
            .update(cx, |picker, cx| picker.show(choices, chosen, cx));
    }

    fn fill_bases(&self, cx: &mut Context<Self>) {
        let Some(base) = &self.shown.base else {
            return;
        };
        let (kind, action) = (self.kind, base.action(self.kind));
        let rows = match kind {
            // A single row would only jump away as soon as the others come.
            Kind::Branch if base.is_loading => vec![],
            _ => base.bases.list(kind, action),
        };
        let row = |(id, label): (BaseId, String)| {
            let own = base.bases.get(&id)?;
            Some(base_row(own, label, action, &self.shown.worktrees))
        };
        let choices = rows.into_iter().filter_map(row).collect();
        let chosen = base.bases.chosen().map(Base::id);
        let (seeks, placeholder) = match (kind, base.is_gitlab) {
            (Kind::Branch, _) => (base.seeks_branches, "Search branches"),
            (Kind::Change, false) => (base.seeks_changes, "Search pull requests"),
            (Kind::Change, true) => (base.seeks_changes, "Search merge requests"),
        };
        let nothing = if seeks {
            "Searching..."
        } else {
            "No matching refs."
        };
        self.bases.update(cx, |picker, cx| {
            picker.set_placeholder(placeholder, cx);
            picker.set_nothing_found(nothing, cx);
            picker.show(choices, chosen, cx);
        });
    }

    const fn spot(&self) -> Spot {
        match self.shown.place {
            Place::Local => Spot::Local,
            Place::NewWorktree => Spot::NewWorktree,
            Place::Existing(_) => Spot::Existing,
        }
    }
}

const fn label_of(spot: Spot) -> &'static str {
    match spot {
        Spot::Local => "Project directory",
        Spot::NewWorktree => "New worktree",
        Spot::Existing => "Existing worktree",
    }
}

const fn icon_of(spot: Spot) -> Icon {
    match spot {
        Spot::Local => Icon::Folder,
        Spot::NewWorktree => Icon::GitBranch,
        Spot::Existing => Icon::FolderGit2,
    }
}

fn quiet(icon: Icon, theme: &Theme) -> AnyElement {
    let icon = icon.draw(icon::SM, Sizing::Pointer);
    icon.text_color(theme.colors.foreground_muted)
        .into_any_element()
}

/// As the host has it. Without a project, it is the icon for that.
fn project_icon(project: Option<&Candidate>, host: &str, theme: &Theme) -> AnyElement {
    match project {
        Some(project) => mark::picture(&project.key, &project.name)
            .on(host, &project.id)
            .into_any_element(),
        None => Icon::NoProject
            .draw(icon::MD, Sizing::Pointer)
            .text_color(theme.colors.foreground_muted)
            .into_any_element(),
    }
}

fn base_icon(base: &Base, theme: &Theme) -> AnyElement {
    let Base::Change(change) = base else {
        return quiet(Icon::GitBranch, theme);
    };
    let signals = &theme.colors.signals;
    let state = change.state.as_deref().unwrap_or_default();
    let (icon, color) = match state.to_lowercase().as_str() {
        "open" | "opened" => (Icon::GitPullRequest, signals.status_success),
        "merged" => (Icon::GitMerge, signals.status_merged),
        "closed" => (Icon::GitPullRequestClosed, signals.status_danger),
        _ => return quiet(Icon::GitPullRequest, theme),
    };
    let icon = icon.draw(icon::SM, Sizing::Pointer);
    icon.text_color(color).into_any_element()
}

fn base_row(
    base: &Base,
    label: String,
    action: Action,
    worktrees: &[CheckoutWorktree],
) -> Row<BaseId> {
    match base {
        Base::Branch(branch) => {
            let held = match action {
                Action::CheckOut => holder(worktrees, branch_name(&branch.reference)),
                Action::BranchOff => None,
            };
            let note = match held {
                Some(own) if own.contains_cwd => Some("In project directory".to_owned()),
                Some(_) => Some("In a worktree".to_owned()),
                None => branch.distance.clone(),
            };
            let row = Row::new(base.id(), label.clone())
                .named(names::branch(&label))
                .spoken(branch.spoken.clone());
            match note {
                Some(note) => row.note(note),
                None => row,
            }
        }
        Base::Change(change) => {
            let row = Row::new(base.id(), change.title.clone())
                .prefix(number_of(change))
                .id(label.clone())
                .spoken(label)
                .named(names::change(change.number));
            match change.body() {
                Some(body) => row.also_found_by(body.to_owned()),
                None => row,
            }
        }
    }
}

/// Below the list of projects.
struct AddProject(gpui::WeakEntity<FieldsView>);

impl Render for AddProject {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = Row::new((), "Add project").quiet_icon(Icon::FolderPlus);
        let row = match sizing(window, cx) {
            Sizing::Pointer => row.shortcut(shortcuts::Action::OpenProject),
            Sizing::Touch => row,
        };
        let fields = self.0.clone();
        choice_button(names::ADD_PROJECT, &row, false, window, cx).on_click(Box::new(
            move |_, window, cx| {
                let _ = fields.update(cx, |fields, cx| {
                    fields.want(FieldsEvent::AddProject, cx);
                    let projects = fields.projects.clone();
                    projects.update(cx, |projects, cx| projects.close(window, cx));
                });
            },
        ))
    }
}

/// The name of the group of a field.
pub(crate) fn group(name: &Name) -> SharedString {
    format!("{}-group", name.as_str()).into()
}

pub(crate) fn opened_by<T: Clone + PartialEq + 'static>(
    field: Control,
    picker: &Entity<Picker<T>>,
) -> Control {
    let toggled = picker.clone();
    let press = move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
        toggled.update(cx, |picker, cx| picker.toggle(window, cx));
    };
    field.on_click(Box::new(press)).child(picker.clone())
}

/// What a field shows, apart from its names.
struct Says {
    icon: AnyElement,
    before: Option<&'static str>,
    value: SharedString,
    after: Option<SharedString>,
}

impl Says {
    fn new(icon: AnyElement, value: impl Into<SharedString>) -> Self {
        Self {
            icon,
            before: None,
            value: value.into(),
            after: None,
        }
    }
}

impl FieldsView {
    fn field(&self, name: Name, label: &'static str, hint: &'static str, says: Says) -> Field {
        Field {
            name,
            label,
            spoken: None,
            hint: Tooltip::new(hint, Side::Top),
            icon: says.icon,
            before: says.before,
            value: says.value,
            after: says.after,
            is_disabled: self.shown.is_locked,
        }
    }

    fn project_field(&self, theme: &Theme) -> Field {
        let says = match &self.shown.choice {
            Choice::Project(project) | Choice::Gone(project) => Says::new(
                project_icon(Some(project), &self.shown.host, theme),
                project.name.clone(),
            ),
            Choice::NoProject => Says::new(project_icon(None, "", theme), "No project"),
            Choice::Nothing => Says::new(quiet(Icon::Folder, theme), "Choose project"),
        };
        let field = self.field(names::PROJECT, "Project", "Choose the project", says);
        Field {
            spoken: Some("Workspace project"),
            hint: field.hint.clone().shortcut(shortcuts::Action::NewWorkspace),
            ..field
        }
    }

    fn host_field(&self, is_compact: bool, theme: &Theme) -> Field {
        let mut hosts = self.shown.hosts.iter();
        let host = hosts.find(|host| host.id == self.shown.host);
        let says = match host {
            Some(host) => {
                let mark = hosts::mark(host, group(&names::HOST), is_compact, theme);
                Says::new(mark.into_any_element(), host.label.clone())
            }
            None => Says::new(quiet(Icon::Server, theme), "Host"),
        };
        self.field(names::HOST, "Host", "Choose the host", says)
    }

    fn place_field(&self, theme: &Theme) -> Field {
        let spot = self.spot();
        let says = Says::new(quiet(icon_of(spot), theme), label_of(spot));
        let hint = "Choose the isolation level";
        Field {
            spoken: Some("Workspace isolation"),
            ..self.field(names::PLACE, "Isolation", hint, says)
        }
    }

    /// `None` as long as nobody works in an existing worktree.
    fn worktree_field(&self, theme: &Theme) -> Option<Field> {
        let Place::Existing(path) = &self.shown.place else {
            return None;
        };
        let all = existing(&self.shown.worktrees);
        let own = all.into_iter().find(|own| own.path == *path)?;
        let says = Says::new(quiet(Icon::GitBranch, theme), own.name);
        let hint = "Choose the worktree to work in";
        Some(self.field(names::WORKTREE, "Worktree", hint, says))
    }

    fn base_field(&self, theme: &Theme) -> Option<Field> {
        let base = self.shown.base.as_ref()?;
        let kind = base.kind();
        let action = base.action(kind);
        let value = match (base.bases.chosen(), action) {
            (Some(Base::Branch(branch)), Action::CheckOut) => branch_name(&branch.reference).into(),
            (Some(base), _) => base.label(),
            (None, _) => "main".to_owned(),
        };
        let (label, before) = match (action, kind, base.is_gitlab) {
            (Action::BranchOff, ..) => ("Base", Some("from")),
            (_, Kind::Branch, _) => ("Branch", None),
            (_, Kind::Change, false) => ("Pull request", None),
            (_, Kind::Change, true) => ("Merge request", None),
        };
        let icon = match kind {
            Kind::Branch => Icon::GitBranch,
            Kind::Change => Icon::GitPullRequest,
        };
        let says = Says {
            before,
            ..Says::new(quiet(icon, theme), value)
        };
        let field = self.field(names::BASE, label, "Choose where to start from", says);
        let has_folder = matches!(self.shown.choice, Choice::Project(_));
        Some(Field {
            spoken: Some("Starting ref"),
            is_disabled: field.is_disabled || !has_folder,
            ..field
        })
    }

    /// All but the last one. Two of them are not always there.
    fn draw_fields(&self, is_compact: bool, window: &Window, cx: &App) -> [Option<Control>; 4] {
        let theme = cx.theme();
        let draw = |field: Field| {
            let group = group(&field.name);
            field.draw(group, is_compact, window, cx)
        };
        let place = self.shown.makes_worktrees.then(|| self.place_field(theme));
        let start = match self.worktree_field(theme) {
            Some(field) => Some(opened_by(draw(field), &self.worktrees)),
            None => {
                let field = self.base_field(theme);
                field.map(|field| opened_by(draw(field), &self.bases))
            }
        };
        [
            Some(opened_by(draw(self.project_field(theme)), &self.projects)),
            Some(opened_by(
                draw(self.host_field(is_compact, theme)),
                &self.hosts,
            )),
            place.map(|field| opened_by(draw(field), &self.places)),
            start,
        ]
    }
}

impl FieldsView {
    fn draw_launch(&self, is_compact: bool, window: &Window, cx: &App) -> Control {
        let field = self.launch_field(cx.theme());
        let group = group(&field.name);
        let menu = self.launches.clone();
        field
            .draw(group, is_compact, window, cx)
            .on_click(Box::new(move |_, window, cx| {
                menu.update(cx, |menu, cx| menu.toggle(window, cx));
            }))
            .child(self.launches.clone())
    }
}

fn kept_free() -> Div {
    div().h(field::HEIGHT).flex_none()
}

impl Render for FieldsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const BELOW: Pixels = px(16.);
        let is_compact = Sizes::new(window, cx).is_compact;
        let fields = self.draw_fields(is_compact, window, cx);
        let launch = self.draw_launch(is_compact, window, cx);
        let row = div()
            .named(names::FIELDS)
            .w_full()
            .flex_none()
            .flex()
            .px_4()
            .mb(BELOW)
            .gap_2();
        if is_compact {
            // What is above the message does not jump when these two come and go.
            let missing = fields.iter().filter(|field| field.is_none()).count();
            return row
                .flex_col()
                .children(fields.into_iter().flatten())
                .child(launch)
                .children((0..missing).map(|_| kept_free()));
        }
        row.items_center()
            .min_h(field::row_height(window, cx))
            .children(fields.into_iter().flatten())
            .child(div().flex_1())
            .child(launch)
    }
}
