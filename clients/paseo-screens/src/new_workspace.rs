//! The page for a new workspace: what the user sets for it, and the box for its first agent.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, FontWeight, Pixels, Subscription, Task, Window, div, px,
};
use jiff::Timestamp;
use paseo_attachments::Item;
use paseo_chat_view::Sides;
use paseo_client::checkouts::Git;
use paseo_client::checkouts::branches::BranchDetail;
use paseo_client::directory::{Agent, Placement, Progress};
use paseo_client::references::{Found, Reference};
use paseo_composer::{For, Isolation as Kept, LastUsed, new_draft};
use paseo_composer_view::MessageBox;
use paseo_protocol::{
    AgentAttachmentText, CheckoutWorktree, CreationSnapshotWorkspace,
    ProjectCheckoutLitePayload as Checkout, WorkspaceProjectDescriptorPayload,
};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{Asked, Shell};
use paseo_ui::storage::storage;
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::new_workspace::{
    Around, Base, Bases, Candidate, Candidates, Choice, Choosing, Isolation, Kind, Offer, Place,
    Setup, Target, Wish, folder_name, usual_base,
};
use paseo_workspaces::{DraftSetup, Folder, FolderKey, HostId, OnHost, ProjectKey};
use paseo_workspaces_view::new_workspace::{
    BaseField, Daemon as Machine, Fields, FieldsEvent, FieldsView, Launches, Link, Way,
};

use crate::answers::Answers;
use crate::boxes::{SPACE, dock, is_compact};
use crate::daemon::Answer;
use crate::launching::Launcher;
use crate::names;
use crate::screens::Screens;

/// In a wide window, the page is this much above the middle.
const BELOW: Pixels = px(60.);

/// What tells a page from others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Origin {
    /// The client's name for the workspace, and for its first agent.
    pub(crate) draft: String,
    /// The agent goes on from another chat.
    pub(crate) is_fork: bool,
}

impl Origin {
    /// Under which name to keep what is written there.
    pub(crate) fn whom(&self) -> For<'_> {
        if self.is_fork {
            For::Fork(&self.draft)
        } else {
            For::Workspace
        }
    }
}

/// The agent whose chat goes on in the new workspace.
#[derive(Debug, Clone)]
pub(crate) struct Forked {
    pub(crate) setup: DraftSetup,
    /// The folder of its project. `None` without a project.
    pub(crate) source: Option<String>,
}

pub(crate) struct Page {
    pub(crate) origin: Origin,
    pub(crate) forked: Option<Forked>,
    /// Of the worktree, if there is a new one.
    pub(crate) folder_name: String,
    wish: Wish,
    choosing: Choosing,
    pub(crate) setup: Setup,
    fields: Entity<FieldsView>,
    /// The text in the list of bases, while that is open.
    seeks: Option<String>,
    branches: Answers<Vec<BranchDetail>>,
    changes: Answers<Vec<Found>>,
    worktrees: Answers<Vec<CheckoutWorktree>>,
    git: Option<Followed>,
    /// The change request that goes with the message only because the workspace starts from it.
    own_change: Option<Reference>,
    /// The workspace is on its way.
    pub(crate) is_pending: bool,
    pub(crate) launcher: Launcher,
    _heard: Subscription,
}

/// How the folder of the project is checked out.
struct Followed {
    folder: FolderKey,
    git: Option<Git>,
    _follow: Task<()>,
}

impl Page {
    pub(crate) fn worktrees(&self) -> &[CheckoutWorktree] {
        self.worktrees.shown().map_or(&[], |all| all)
    }

    fn usual_base(&self) -> Option<Base> {
        usual_base(self.git.as_ref()?.git.as_ref()?, self.forked.is_some())
    }
}

/// The two crates don't know each other.
const fn from_kept(kept: Kept) -> Isolation {
    match kept {
        Kept::Local => Isolation::Local,
        Kept::Worktree => Isolation::Worktree,
    }
}

const fn to_keep(isolation: Isolation) -> Kept {
    match isolation {
        Isolation::Local => Kept::Local,
        Isolation::Worktree => Kept::Worktree,
    }
}

const fn nothing_to_show() -> Fields {
    Fields {
        projects: vec![],
        choice: Choice::Nothing,
        has_no_project: false,
        host: String::new(),
        hosts: vec![],
        place: Place::Local,
        makes_worktrees: false,
        worktrees: vec![],
        base: None,
        launch: Launches {
            chosen: Target::Chat,
            profiles: vec![],
        },
        is_locked: false,
    }
}

/// All ways to the page.
impl Screens {
    /// By the button, whose workspace is not for a certain project.
    pub(crate) fn new_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.selected.as_ref().zip(self.workspace());
        let wish = open.map(|(key, said)| self.wish_beside(&key.host, said));
        self.open_page(wish.unwrap_or_default(), window, cx);
    }

    /// For no certain project.
    pub(crate) fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_page(Wish::default(), window, cx);
    }

    /// The first agent goes on from the chat of another one, and gets to know what was `said`.
    pub(crate) fn fork_to_workspace(
        &mut self,
        host: &HostId,
        agent: &Agent,
        said: AgentAttachmentText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let origin = Origin {
            draft: new_draft(Timestamp::now().as_duration().unsigned_abs()),
            is_fork: true,
        };
        let forked = DraftSetup::of(agent).map(|setup| Forked {
            setup,
            source: source_of(agent),
        });
        self.uncover_page(window, cx);
        let draft = origin.draft.clone();
        self.show_new_page(origin, forked, self.wish_of(host, agent), window, cx);
        if let Some(own) = self.new_agents.box_of(&draft).cloned() {
            own.update(cx, |own, cx| own.add(vec![Item::Chat(said)], cx));
        }
    }

    /// The new workspace is where the agent is.
    fn wish_of(&self, host: &HostId, agent: &Agent) -> Wish {
        let project = match &agent.placement {
            Placement::Nowhere => {
                return Wish {
                    project: None,
                    no_project: self.hosts.told(host).adds_loose_workspaces,
                };
            }
            Placement::Unsaid => None,
            Placement::Project(project) => {
                let id = Some(project.project_key.trim()).filter(|id| !id.is_empty());
                let known = id.zip(source_of(agent));
                known.map(|(id, source)| {
                    Candidate::untold(&host.0, id, &project.project_name, &source)
                })
            }
        };
        Wish {
            project,
            no_project: false,
        }
    }

    /// By the keys, which let the user choose the project if the page is open.
    pub(crate) fn press_new_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.page.as_ref().map(|page| page.fields.clone());
        match fields {
            Some(fields) => fields.update(cx, |fields, cx| fields.choose_project(window, cx)),
            None => self.new_workspace(window, cx),
        }
    }

    /// `None` for one without a project.
    pub(crate) fn new_workspace_in(
        &mut self,
        project: Option<&ProjectKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = project.and_then(|key| {
            let all = self.candidates().all;
            all.into_iter().find(|project| project.key == *key)
        });
        let wish = Wish {
            no_project: project.is_none(),
            project,
        };
        self.open_page(wish, window, cx);
    }

    /// In a project that the daemon just added, and may not have told of with all others yet.
    pub(crate) fn new_workspace_in_added(
        &mut self,
        said: &WorkspaceProjectDescriptorPayload,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (id, folder) = (&said.project_id, &said.project_root_path);
        let told = self.candidates().all.into_iter();
        let mut told = told.filter(|project| project.id == *id);
        let untold =
            |host: HostId| Candidate::untold(&host.0, id, &said.project_display_name, folder);
        let project = told.next().or_else(|| self.host().map(untold));
        let wish = Wish {
            project,
            no_project: false,
        };
        self.open_page(wish, window, cx);
    }

    /// One more like this one.
    fn wish_beside(&self, host: &HostId, said: &CreationSnapshotWorkspace) -> Wish {
        let Some(id) = &said.project_id else {
            return Wish {
                no_project: true,
                ..Wish::default()
            };
        };
        let Candidates { all, others } = self.candidates();
        if others.iter().any(|project| project.id == *id) {
            return Wish::default();
        }
        let told = all.into_iter().find(|project| project.id == *id);
        Wish {
            project: told.or_else(|| project_of(host, said)),
            no_project: false,
        }
    }

    /// Remembers it for when the daemon does not have the open workspace any more.
    pub(crate) fn remember_project(&mut self) {
        if let Some((key, said)) = self.selected.as_ref().zip(self.workspace()) {
            self.open_project = project_of(&key.host, said);
        }
    }

    /// The daemon does not have the open workspace any more, so its project gets a new one.
    pub(crate) fn replace_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Another daemon has other projects.
        let project = self.open_project.take().filter(|_| self.is_here());
        let wish = Wish {
            project,
            no_project: false,
        };
        self.open_page(wish, window, cx);
    }

    /// Whoever has no workspace open makes one.
    pub(crate) fn needs_page(&self) -> bool {
        self.selected.is_none()
            && self.page.is_none()
            && self.told().host.is_some()
            && self.told().directory.workspaces_progress == Progress::Ready
    }

    fn open_page(&mut self, wish: Wish, window: &mut Window, cx: &mut Context<Self>) {
        self.uncover_page(window, cx);
        let is_same = |page: &Page| !page.origin.is_fork && page.wish == wish;
        if self.page.as_ref().is_some_and(is_same) {
            return;
        }
        let origin = Origin {
            draft: new_draft(Timestamp::now().as_duration().unsigned_abs()),
            is_fork: false,
        };
        self.show_new_page(origin, None, wish, window, cx);
    }

    fn uncover_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        // Without the shell there is nothing left to show it in.
        let _ = self.shell.update(cx, |shell, cx| {
            shell.uncover(cx);
            shell.leave_front(window, cx);
        });
    }

    fn show_new_page(
        &mut self,
        origin: Origin,
        forked: Option<Forked>,
        wish: Wish,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clock = self.clock.clone();
        let fields = cx.new(|cx| FieldsView::new(nothing_to_show(), move |cx| clock(cx), cx));
        self.page = Some(Page {
            origin,
            forked,
            folder_name: folder_name(uuid::Uuid::new_v4().as_u128()),
            choosing: Choosing::new(wish.clone()),
            wish,
            setup: Setup::default(),
            seeks: None,
            branches: Answers::default(),
            changes: Answers::default(),
            worktrees: Answers::default(),
            git: None,
            own_change: None,
            is_pending: false,
            launcher: Launcher::default(),
            _heard: cx.subscribe_in(&fields, window, Self::hear_fields),
            fields,
        });
        self.selected = None;
        self.show_in_shell(None, cx);
        self.show(window, cx);
    }
}

/// As its workspace tells of it, which can be gone from the list already.
fn project_of(host: &HostId, said: &CreationSnapshotWorkspace) -> Option<Candidate> {
    let text = |text: &Option<String>| text.clone().unwrap_or_default();
    let own_name = said.project_custom_name.clone().flatten();
    let name = own_name.unwrap_or_else(|| text(&said.project_display_name));
    Some(Candidate::untold(
        &host.0,
        said.project_id.as_deref()?,
        &name,
        &text(&said.project_root_path),
    ))
}

/// What the page shows.
impl Screens {
    pub(crate) fn candidates(&self) -> Candidates {
        let Some(id) = self.host() else {
            return Candidates::default();
        };
        let going = self.going(&id);
        let host = self.told_host(&id, &going);
        host.map_or_else(Candidates::default, |host| Candidates::of(&host))
    }

    fn offer<'a>(&self, projects: &'a Candidates) -> Offer<'a> {
        Offer {
            projects,
            is_complete: self.told().directory.workspaces_progress == Progress::Ready,
            has_no_project: self.told().adds_loose_workspaces,
        }
    }

    /// The project of the workspace that was open last.
    fn last_project(&self) -> Option<String> {
        self.hosts
            .workspace(self.last.as_ref()?)?
            .project_id
            .clone()
    }

    pub(crate) fn choice(&self, page: &Page) -> Choice {
        page.choosing.choice(self.offer(&self.candidates()))
    }

    pub(crate) fn around<'a>(
        &self,
        worktrees: &'a [CheckoutWorktree],
        choice: &Choice,
    ) -> Around<'a> {
        let is_git = match choice {
            Choice::Project(project) => project.is_git,
            // Nobody can tell.
            Choice::Gone(_) => true,
            Choice::NoProject | Choice::Nothing => false,
        };
        Around {
            worktrees,
            makes_worktrees: is_git && self.told().adds_workspaces,
            chooses_action: self.told().chooses_actions,
        }
    }

    pub(crate) fn chosen_place(&self, page: &Page, choice: &Choice) -> Place {
        let usual = self.new_agents.last.isolation().map(from_kept);
        page.setup
            .place(usual, self.around(page.worktrees(), choice))
    }

    /// Whether the workspace gets a new worktree. Old daemons can't do anything else.
    pub(crate) fn makes_worktree(&self, page: &Page, choice: &Choice) -> bool {
        !self.told().adds_workspaces || self.chosen_place(page, choice) == Place::NewWorktree
    }

    pub(crate) fn chosen_base(page: &Page) -> Option<Base> {
        page.setup.base().cloned().or_else(|| page.usual_base())
    }

    /// Where the first agent works, or will start from. Empty without a project.
    pub(crate) fn folder_of_page(&self, page: &Page) -> String {
        let choice = self.choice(page);
        let Choice::Project(project) = &choice else {
            return String::new();
        };
        match self.chosen_place(page, &choice) {
            Place::Existing(path) => path,
            Place::Local | Place::NewWorktree => project.folder.clone(),
        }
    }

    /// Brings the fields up to date. The box comes with those of all new agents.
    pub(crate) fn show_page(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(mut page) = self.page.take() else {
            return;
        };
        let projects = self.candidates();
        let offer = self.offer(&projects);
        page.choosing.follow(offer, self.last_project().as_deref());
        let choice = page.choosing.choice(offer);
        page.setup.follow(&choice);
        self.look_up(&mut page, &choice, window, cx);
        let fields = self.fields(&page, projects.all, choice);
        page.fields.update(cx, |view, cx| view.show(fields, cx));
        self.page = Some(page);
    }

    fn fields(&self, page: &Page, projects: Vec<Candidate>, choice: Choice) -> Fields {
        let around = self.around(page.worktrees(), &choice);
        let base = self.makes_worktree(page, &choice).then(|| BaseField {
            bases: Bases::new(
                page.branches.shown().map_or(&[], |all| all),
                page.changes.shown().map_or(&[], |all| all),
                Self::chosen_base(page),
            ),
            for_branch: page.setup.action(Kind::Branch, around),
            for_change: page.setup.action(Kind::Change, around),
            chooses_action: around.chooses_action,
            is_gitlab: self.is_gitlab(),
            is_loading: page.branches.shown().is_none() && page.branches.is_running(),
            seeks_branches: page.branches.is_running(),
            seeks_changes: page.changes.is_running(),
        });
        Fields {
            projects,
            has_no_project: self.told().adds_loose_workspaces,
            host: self.told().host.clone().unwrap_or_default(),
            hosts: self.machine().into_iter().collect(),
            place: self.chosen_place(page, &choice),
            makes_worktrees: around.makes_worktrees,
            worktrees: around.worktrees.to_vec(),
            choice,
            base,
            launch: self.launches(page),
            is_locked: page.is_pending,
        }
    }

    fn is_gitlab(&self) -> bool {
        let mut known = self.boxes.repositories.values();
        known.any(|known| known.is_at("gitlab"))
    }

    /// Whether the page has to know where the repository is hosted.
    pub(crate) fn page_wants_forge(&self) -> bool {
        self.page.as_ref().is_some_and(|page| {
            let has_change = matches!(page.setup.base(), Some(Base::Change(_)));
            has_change || self.makes_worktree(page, &self.choice(page))
        })
    }

    fn machine(&self) -> Option<Machine> {
        let id = self.told().host.clone()?;
        let machine = &self.told().machine;
        let label = Some(&machine.label).filter(|label| !label.is_empty());
        Some(Machine {
            label: label.unwrap_or(&id).clone().into(),
            id,
            icon: machine.icon.unwrap_or(Icon::Server),
            link: if self.told().is_connected {
                Link::Online
            } else {
                Link::Connecting
            },
            way: machine.address.clone().map(|address| Way {
                icon: Icon::Network,
                label: "Direct".into(),
                address: Some(address.into()),
            }),
        })
    }
}

/// What the page asks of the daemon.
impl Screens {
    fn look_up(&self, page: &mut Page, choice: &Choice, window: &Window, cx: &mut Context<Self>) {
        let Choice::Project(project) = choice else {
            page.git = None;
            page.seeks = None;
            return;
        };
        let Some(host) = self.host() else { return };
        let folder = OnHost::new(host, Folder::new(&*project.folder));
        let (key, folder) = (&folder, &*project.folder);
        self.follow_git(page, key, cx);
        let told = self.hosts.told(key.host());
        let daemon = self.hosts.daemon(key.host());
        let Some(daemon) = daemon.filter(|_| told.is_connected) else {
            page.branches.leave();
            page.changes.leave();
            page.worktrees.leave();
            return;
        };
        let now = cx.background_executor().now();
        if told.lists_worktrees && page.worktrees.want(key, "", now) {
            let answer = daemon.list_worktrees(folder);
            Self::ask(
                page,
                key,
                "",
                answer,
                |page| &mut page.worktrees,
                window,
                cx,
            );
        }
        let seeks = page.seeks.clone();
        if seeks.is_some() || self.makes_worktree(page, choice) {
            let text = seeks.clone().unwrap_or_default();
            if page.branches.want(key, &text, now) {
                let answer = daemon.list_branches(folder, &text);
                Self::ask(
                    page,
                    key,
                    &text,
                    answer,
                    |page| &mut page.branches,
                    window,
                    cx,
                );
            }
        }
        match seeks {
            Some(text) if page.changes.want(key, &text, now) => {
                let answer = daemon.search_changes(folder, &text);
                Self::ask(
                    page,
                    key,
                    &text,
                    answer,
                    |page| &mut page.changes,
                    window,
                    cx,
                );
            }
            Some(_) => {}
            None => page.changes.leave(),
        }
    }

    fn ask<T: 'static>(
        page: &Page,
        folder: &FolderKey,
        text: &str,
        answer: Answer<T>,
        own: fn(&mut Page) -> &mut Answers<T>,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let (draft, folder, text) = (page.origin.draft.clone(), folder.clone(), text.to_owned());
        cx.spawn_in(window, async move |screens, cx| {
            // As in Paseo, the list only stays as it was if this fails.
            let said = answer.await.ok();
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                let now = cx.background_executor().now();
                let page = screens.page.as_mut();
                if let Some(page) = page.filter(|page| page.origin.draft == draft) {
                    own(page).answered(&folder, &text, said, now);
                    screens.show(window, cx);
                }
            });
        })
        .detach();
    }

    fn follow_git(&self, page: &mut Page, folder: &FolderKey, cx: &mut Context<Self>) {
        if page.git.as_ref().is_some_and(|own| own.folder == *folder) {
            return;
        }
        let Some((daemon, id)) = self.hosts.daemon_of(folder) else {
            return;
        };
        let (screens, window) = (cx.weak_entity(), self.window);
        let (draft, own) = (page.origin.draft.clone(), folder.clone());
        let hear = move |git, cx: &mut App| {
            // There may be no window any more.
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| {
                    let page = screens
                        .page
                        .as_mut()
                        .filter(|page| page.origin.draft == draft);
                    let known = page.and_then(|page| page.git.as_mut());
                    if let Some(known) = known.filter(|known| known.folder == own) {
                        known.git = git;
                        screens.show(window, cx);
                    }
                })
            });
        };
        page.git = Some(Followed {
            folder: folder.clone(),
            git: None,
            _follow: daemon.follow_git(id.as_str(), Box::new(hear), cx),
        });
    }
}

/// What the user sets.
impl Screens {
    fn hear_fields(
        &mut self,
        _: &Entity<FieldsView>,
        event: &FieldsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldsEvent::Project(key) => {
                let all = self.candidates().all;
                let project = all.iter().find(|project| project.key == *key);
                if let Some(project) = project {
                    self.move_page(cx, |_, choosing| choosing.pick(project));
                }
            }
            FieldsEvent::NoProject => self.move_page(cx, |screens, choosing| {
                let projects = screens.candidates();
                let last = screens.last_project();
                choosing.pick_no_project(screens.offer(&projects), last.as_deref());
            }),
            FieldsEvent::AddHost => {
                let _ = self
                    .shell
                    .update(cx, |_, cx| cx.emit(Asked::DirectConnection));
            }
            FieldsEvent::AddProject => self.ask_for_project(window, cx),
            // The app has one daemon at a time.
            FieldsEvent::Host(_) => {}
            FieldsEvent::Isolation(isolation) => {
                if let Some(page) = &mut self.page {
                    page.setup.choose_isolation(*isolation);
                }
                let last = &mut self.new_agents.last;
                last.choose_isolation(to_keep(*isolation));
                storage(cx).write(LastUsed::NAME, &last.write());
            }
            FieldsEvent::Existing(path) => {
                if let Some(page) = &mut self.page {
                    page.setup.choose_existing(path.clone());
                }
            }
            FieldsEvent::Base(base) => self.choose_base((**base).clone(), cx),
            FieldsEvent::Action(kind, action) => {
                if let Some(page) = &mut self.page {
                    page.setup.choose_action(*kind, *action);
                }
            }
            FieldsEvent::Launch(target) => {
                if let Some(page) = &mut self.page {
                    page.launcher.chosen = Some(target.clone());
                }
            }
            FieldsEvent::ManageProfiles => {
                let ask = |_: &mut Shell, cx: &mut Context<Shell>| cx.emit(Asked::TerminalProfiles);
                // Without the shell there is nothing left to show them in.
                let _ = self.shell.update(cx, ask);
            }
            FieldsEvent::Seek(text) => {
                if let Some(page) = &mut self.page {
                    page.branches.leave();
                    page.changes.leave();
                    page.seeks = text.as_ref().map(|text| text.trim().to_owned());
                }
            }
            FieldsEvent::Done => {
                // On a phone, this would only bring the keyboard back.
                if let Some(own) = self.shown_box().filter(|_| !Pointer::of(cx).is_finger()) {
                    own.update(cx, |own, cx| own.focus(window, cx));
                }
                return;
            }
        }
        self.show(window, cx);
    }

    /// The change requests of the old project are none of the new one.
    fn move_page(&mut self, cx: &mut Context<Self>, pick: impl FnOnce(&Self, &mut Choosing)) {
        let Some(mut page) = self.page.take() else {
            return;
        };
        let id = |choice: Choice| match choice {
            Choice::Project(project) | Choice::Gone(project) => Some(project.id),
            Choice::NoProject | Choice::Nothing => None,
        };
        let before = id(self.choice(&page));
        pick(self, &mut page.choosing);
        if id(self.choice(&page)) != before {
            page.setup.forget_base();
            page.own_change = None;
            if let Some(own) = self.new_agents.box_of(&page.origin.draft).cloned() {
                own.update(cx, |own, cx| own.remove_changes(cx));
            }
        }
        self.page = Some(page);
    }

    /// The first agent also hears of the change request that it starts from.
    fn choose_base(&mut self, base: Base, cx: &mut Context<Self>) {
        let Some(mut page) = self.page.take() else {
            return;
        };
        let worktrees = page.worktrees.shown().map_or(&[][..], |all| all);
        let around = self.around(worktrees, &self.choice(&page));
        let is_another = page.setup.choose_base(base.clone(), around);
        if let Some(own) = self
            .new_agents
            .box_of(&page.origin.draft)
            .filter(|_| is_another)
        {
            let before = page.own_change.take();
            page.own_change = own.update(cx, |own, cx| attach_base(own, before, &base, cx));
        }
        self.page = Some(page);
    }

    /// The text has a link to one more change request, from which the workspace can start.
    pub(crate) fn expect_change(&mut self) {
        if let Some(page) = &mut self.page {
            page.setup.expect_change();
        }
    }

    pub(crate) fn found_change(
        &mut self,
        change: Found,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = &mut self.page {
            page.setup.found_change(change);
            self.show(window, cx);
        }
    }

    pub(crate) fn draw_page(&self, page: &Page, window: &Window, cx: &Context<Self>) -> AnyElement {
        let terminal = page.terminal_box().cloned();
        let chat = self.new_agents.box_of(&page.origin.draft).cloned();
        // A terminal takes no files.
        let takes_files = chat.clone().filter(|_| terminal.is_none());
        let Some(own) = terminal.or(chat) else {
            return div().into_any_element();
        };
        let whole = div().relative().size_full().flex().flex_col();
        let whole = if own.read(cx).is_large() {
            whole.child(dock(own.clone(), Sides::PLAIN, window, cx))
        } else if is_compact(window) {
            whole
                .child(div().flex_1())
                .child(page.fields.clone())
                .child(dock(own.clone(), Sides::PLAIN, window, cx))
        } else {
            let theme = cx.theme();
            let size = theme.font_sizes.xl2;
            let title = div()
                .named(names::NEW_WORKSPACE_TITLE)
                .flex_none()
                .mb_8()
                .pl_6()
                .pr_4()
                .text_size(size)
                .line_height(line_height(size, window))
                .font_weight(FontWeight::NORMAL)
                .text_color(theme.colors.foreground)
                .child("New workspace");
            whole.items_center().justify_center().pb(BELOW).child(
                div()
                    .w_full()
                    .min_h_0()
                    .max_w(theme.content_width)
                    .flex()
                    .flex_col()
                    .child(title)
                    .child(page.fields.clone())
                    .child(div().min_h_0().px(SPACE).flex().child(own.clone()))
                    .child(Self::draw_import(window, cx)),
            )
        };
        let whole = whole.named(names::NEW_WORKSPACE);
        self.with_drops(&page.origin.draft, self.host(), takes_files, whole, cx)
            .into_any_element()
    }
}

/// The folder of the project that this agent works in. `None` without a project.
fn source_of(agent: &Agent) -> Option<String> {
    let checked_out = match &agent.placement {
        Placement::Nowhere => return None,
        Placement::Unsaid => "",
        Placement::Project(project) => match &project.checkout {
            Checkout::Option(own) => &own.cwd,
            Checkout::Option_(own) => &own.cwd,
            Checkout::Option__(own) => &own.cwd,
        },
    };
    let folders = [checked_out, &agent.said.cwd].map(str::trim);
    let folder = folders.into_iter().find(|folder| !folder.is_empty());
    folder.map(Into::into)
}

/// Puts the change request of the new base in place of the one `before`. Tells which one goes with
/// the message only because of that.
fn attach_base(
    own: &mut MessageBox,
    before: Option<Reference>,
    base: &Base,
    cx: &mut Context<MessageBox>,
) -> Option<Reference> {
    if let Some(before) = before {
        own.remove(before, cx);
    }
    let Base::Change(change) = base else {
        return None;
    };
    let reference = change.reference();
    let is_there = |item: &Item| item.reference() == Some(reference);
    if own.items().iter().any(is_there) {
        return None;
    }
    own.add(vec![Item::Reference((**change).clone())], cx);
    Some(reference)
}
