//! The projects of a host: the list of them, and the page of one.
//!
//! Not there yet: removing a project.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    App, AsyncApp, Context, Div, Entity, FontWeight, Role, SharedString, Task, WeakEntity, Window,
    div, px,
};
use paseo_settings::project::{File, ReadProblem, Revision, SaveProblem};
use paseo_settings::project_icon::NewIcon;
use paseo_ui::alert::{Alert, Kind as AlertKind, Size};
use paseo_ui::card::{
    Density, Detail, Room, detail_row, line, round, row, rows, section, text_name,
};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::form::WRONG;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::{Name, Named};
use paseo_ui::project_tile::{initial, project_tile};
use paseo_ui::shell::Shell;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_ui::toast::{self, Toast};
use serde_json::Value;

use crate::heading::{Parent, Subject, heading};
use crate::names;
use crate::project_edit::{Part, ProjectEdit, Save};
use crate::project_form::{FormWish, ProjectForm};

/// A project of the host that the settings are about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// What the daemon calls it.
    pub id: SharedString,
    /// Decides its color.
    pub key: SharedString,
    /// What it is called now.
    pub name: SharedString,
    /// The name that somebody gave it.
    pub own_name: Option<SharedString>,
    /// The folder with its `paseo.json`.
    pub root: SharedString,
    /// Whether somebody chose its icon.
    pub has_own_icon: bool,
}

/// All that is known of the projects of a host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Projects {
    /// The id of the host.
    pub host: SharedString,
    /// Whether somebody can choose their icons.
    pub takes_icons: bool,
    /// In the order in which they are listed.
    pub all: Vec<Project>,
    pub is_loading: bool,
    /// Why they could not be read, with the name of the host.
    pub problem: Option<SharedString>,
}

/// Reaches the daemon with the projects.
pub trait ProjectStore {
    fn read(&self, root: &str, cx: &App) -> Task<Result<File, ReadProblem>>;

    /// Writes the whole file, if it still has this revision.
    fn write(
        &self,
        root: &str,
        config: Value,
        known: Option<Revision>,
        cx: &App,
    ) -> Task<Result<File, SaveProblem>>;

    /// Without a name, the daemon goes back to its own. An error says why it was refused.
    fn rename(&self, id: &str, name: Option<&str>, cx: &App) -> Task<Result<(), String>>;

    /// Gives a project this picture, or lets the daemon find one again.
    fn set_icon(&self, id: &str, picture: Option<&[u8]>, cx: &App) -> Task<Result<(), String>>;

    /// Gets a picture, or the icon of a website, for a project.
    fn load_icon(&self, address: &str, cx: &App) -> Task<Result<Arc<[u8]>, String>>;
}

/// What was read of a project. It stays while it is read again.
#[derive(Default)]
struct Read {
    answer: Option<Result<File, ReadProblem>>,
    reading: Option<Task<()>>,
}

impl Read {
    /// What there is to see now. None while the first answer is on its way.
    fn shown(&self) -> Option<&Result<File, ReadProblem>> {
        let is_unanswered = matches!(self.answer, Some(Err(ReadProblem::Unanswered(_))));
        let answer = self.answer.as_ref();
        answer.filter(|_| !is_unanswered || self.reading.is_none())
    }
}

pub(crate) struct ProjectPages {
    shell: WeakEntity<Shell>,
    store: Option<Rc<dyn ProjectStore>>,
    projects: Projects,
    is_online: bool,
    open: Option<SharedString>,
    /// By the folder.
    files: BTreeMap<SharedString, Read>,
    /// Of the open project, by its folder.
    form: Option<(SharedString, Entity<ProjectForm>)>,
    sizing: Sizing,
    is_compact: bool,
}

impl ProjectPages {
    pub(crate) fn new(shell: &Entity<Shell>) -> Self {
        Self {
            shell: shell.downgrade(),
            store: None,
            projects: Projects::default(),
            is_online: false,
            open: None,
            files: BTreeMap::new(),
            form: None,
            sizing: Sizing::Pointer,
            is_compact: false,
        }
    }

    /// For another host.
    pub(crate) fn set_store(
        &mut self,
        store: Option<Rc<dyn ProjectStore>>,
        cx: &mut Context<Self>,
    ) {
        self.store = store;
        self.projects = Projects::default();
        self.files.clear();
        self.form = None;
        self.open = None;
        cx.notify();
    }

    pub(crate) fn set_projects(&mut self, projects: Projects, cx: &mut Context<Self>) {
        if self.projects != projects {
            self.projects = projects;
            self.read_open(cx);
            cx.notify();
        }
    }

    pub(crate) fn set_online(&mut self, is_online: bool, cx: &mut Context<Self>) {
        if self.is_online != is_online {
            self.is_online = is_online;
            self.read_open(cx);
            cx.notify();
        }
    }

    pub(crate) const fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The page of this project, or the list.
    pub(crate) fn open(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        self.open = id;
        // What was typed and not saved is gone, as in Paseo.
        self.form = None;
        if let Some(root) = self.project().map(|project| project.root.clone()) {
            self.read(root, cx);
        }
        cx.notify();
    }

    /// Call it before each time it is drawn.
    pub(crate) const fn fit(&mut self, is_compact: bool, sizing: Sizing) {
        self.is_compact = is_compact;
        self.sizing = sizing;
    }

    /// The open one, if it can be changed.
    fn project(&self) -> Option<&Project> {
        let open = self.open.as_ref()?;
        let project = self.projects.all.iter().find(|own| own.id == *open)?;
        (self.is_online && !project.root.trim().is_empty()).then_some(project)
    }

    /// The page can be open before the project is known.
    fn read_open(&mut self, cx: &mut Context<Self>) {
        let root = self.project().map(|project| project.root.clone());
        if let Some(root) = root.filter(|root| !self.files.contains_key(root)) {
            self.read(root, cx);
        }
    }

    fn read(&mut self, root: SharedString, cx: &mut Context<Self>) {
        let Some(store) = &self.store else {
            return;
        };
        let read = self.files.entry(root.clone()).or_default();
        if read.reading.is_some() {
            return;
        }
        let answer = store.read(&root, cx);
        read.reading = Some(cx.spawn(async move |pages, cx| {
            let answer = answer.await;
            let _ = pages.update(cx, |pages, cx| {
                let read = pages.files.entry(root).or_default();
                read.answer = Some(answer);
                if let Some(done) = read.reading.take() {
                    done.detach();
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn hear(
        &mut self,
        form: &Entity<ProjectForm>,
        root: &SharedString,
        wish: &FormWish,
        cx: &mut Context<Self>,
    ) {
        let (config, known) = match wish {
            FormWish::Reload => return self.read(root.clone(), cx),
            FormWish::Save(config, known) => (config.clone(), *known),
        };
        let Some(store) = &self.store else {
            return;
        };
        let written = store.write(root, config, known, cx);
        let (form, root) = (form.downgrade(), root.clone());
        // It goes on when the person leaves the page meanwhile.
        cx.spawn(async move |pages, cx| {
            let written = written.await;
            let _ = pages.update(cx, |pages, cx| {
                let problem = written.as_ref().err().copied();
                if let Ok(file) = written {
                    pages.files.entry(root).or_default().answer = Some(Ok(file));
                    toast::show(Toast::success("Project saved"), cx);
                }
                let _ = form.update(cx, |form, cx| form.hear_saved(problem, cx));
                cx.notify();
            });
        })
        .detach();
    }

    fn edit(&self, project: &Project, window: &mut Window, cx: &mut Context<Self>) {
        let (host, takes_icons) = (self.projects.host.clone(), self.projects.takes_icons);
        let sheet = cx.new(|cx| ProjectEdit::new(project, host, takes_icons, window, cx));
        let id = project.id.clone();
        cx.subscribe(&sheet, move |this, sheet, wanted: &Save, cx| {
            let Some(store) = this.store.clone() else {
                return;
            };
            let (sheet, id, wanted) = (sheet.downgrade(), id.clone(), wanted.clone());
            cx.spawn(async move |_, cx| {
                let result = save(&*store, &id, wanted, cx).await;
                cx.update(|cx| {
                    if result.is_ok() {
                        toast::show(Toast::success("Project updated"), cx);
                    }
                    let _ = sheet.update(cx, |sheet, cx| sheet.hear_saved(result, cx));
                });
            })
            .detach();
        })
        .detach();
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::PROJECT_SHEET, sheet, window, cx);
        });
    }

    /// The form for this file. A file that changed on the disk gets a new one.
    fn form(
        &mut self,
        root: &SharedString,
        file: &File,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ProjectForm> {
        let sizing = self.sizing;
        if let Some((of, form)) = &self.form
            && of == root
            && form.read(cx).is_for(file)
        {
            form.update(cx, |form, _| form.follow(file, sizing));
            return form.clone();
        }
        let shell = self.shell.clone();
        let form = cx.new(|cx| {
            let mut form = ProjectForm::new(file, shell, window, cx);
            form.follow(file, sizing);
            form
        });
        let of = root.clone();
        cx.subscribe(&form, move |this, form, wish, cx| {
            this.hear(&form, &of, wish, cx);
        })
        .detach();
        self.form = Some((root.clone(), form.clone()));
        form
    }

    fn list(&self, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let muted = theme.colors.foreground_muted;
        if self.projects.all.is_empty() {
            let content = if self.projects.is_loading {
                let name = Name::of(names::PROJECTS.as_str(), "loading");
                spinner(name, SpinnerSize::Large, muted).into_any_element()
            } else {
                let size = theme.font_sizes.base;
                div()
                    .named(text_name("No projects yet"))
                    .text_size(size)
                    .line_height(line(size, window))
                    .text_color(muted)
                    .child("No projects yet")
                    .into_any_element()
            };
            return div().flex().justify_center().p_6().child(content);
        }
        let problem = self.projects.problem.clone().map(|problem| {
            let size = theme.font_sizes.sm;
            div()
                .named(names::PROJECT_PROBLEM)
                .p_3()
                .mb_3()
                .rounded(radius::LG)
                .border_1()
                .border_color(theme.colors.border)
                .text_size(size)
                .line_height(line(size, window))
                .text_color(WRONG)
                .child(problem)
        });
        let last = self.projects.all.len().saturating_sub(1);
        let own = self.projects.all.iter().enumerate().map(|(at, project)| {
            let tile = project_tile(&project.key, initial_or_mark(&project.name), icon::MD)
                .on(&self.projects.host, &project.id)
                .text_size(theme.font_sizes.sm)
                .line_height(line(theme.font_sizes.sm, window));
            let detail = Detail {
                label: project.name.clone(),
                icon: Some(tile.into_any_element()),
                ..Detail::default()
            };
            let row = detail_row(
                names::project(&project.key),
                detail,
                Some(Self::press_open(Some(project.id.clone()), cx)),
                Density::Page(self.sizing),
                theme,
                window,
            );
            round(row, (at == 0, at == last))
        });
        div().children(problem).child(rows(own, theme))
    }

    fn press_open(id: Option<SharedString>, cx: &Context<Self>) -> Press {
        Box::new(cx.listener(move |this, _, _, cx| this.open(id.clone(), cx)))
    }

    fn title(&self, project: Option<&Project>, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let subject = project.map(|project| {
            let tile = project_tile(&project.key, initial_or_mark(&project.name), px(28.))
                .on(&self.projects.host, &project.id)
                .text_size(size)
                .line_height(line(size, window))
                .font_weight(FontWeight::MEDIUM);
            let edit = div()
                .named(names::EDIT_PROJECT)
                .role(Role::Button)
                .aria_label("Edit project")
                .p_1()
                .child(
                    Icon::Pencil
                        .draw(icon::SM, Sizing::Pointer)
                        .text_color(theme.colors.foreground_muted),
                );
            let own = project.clone();
            let edit = Control::new(names::EDIT_PROJECT, edit, Ring::Around(radius::MD)).on_click(
                Box::new(cx.listener(move |this, _, window, cx| this.edit(&own, window, cx))),
            );
            Subject {
                name: names::PROJECT_TITLE,
                label: project.name.clone(),
                icon: Some(tile.into_any_element()),
                end: Some(edit.into_any_element()),
            }
        });
        let parent = Parent {
            name: names::PROJECT_BACK,
            label: "Projects",
            spoken: "Back to projects",
            back: Self::press_open(None, cx),
        };
        heading(parent, subject, self.is_compact, window, cx)
    }

    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let project = self.project().cloned();
        let title = self.title(project.as_ref(), window, cx);
        let page = div().flex().flex_col().child(title);
        let Some(project) = project else {
            return page.child(self.nothing(window, cx));
        };
        let answer = self.files.get(&project.root).and_then(Read::shown).cloned();
        let content = match &answer {
            None => {
                let name = Name::of("project", "loading");
                let color = cx.theme().colors.foreground_muted;
                let spinner = spinner(name, SpinnerSize::Small, color);
                return page.child(div().p_6().flex().justify_center().child(spinner));
            }
            Some(Ok(file)) => {
                let form = self.form(&project.root, file, window, cx);
                form.into_any_element()
            }
            Some(Err(problem)) => self
                .problem(&project, problem, window, cx)
                .into_any_element(),
        };
        page.child(content).child(self.removal(window, cx))
    }

    /// The project is gone, or its host can't be reached.
    fn nothing(&self, window: &Window, cx: &Context<Self>) -> Div {
        const TEXT: &str = "This project isn't editable on this host.";
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let text = div()
            .named(text_name(TEXT))
            .text_size(size)
            .line_height(line(size, window))
            .text_color(theme.colors.foreground_muted)
            .child(TEXT);
        // In a narrow window, the header has the way back.
        let back = (!self.is_compact).then(|| {
            TextButton::new(names::PROJECT_LEAVE, "Back to projects", Look::Second)
                .draw(self.sizing, window, cx)
                .on_click(Self::press_open(None, cx))
        });
        div()
            .p_4()
            .flex()
            .flex_col()
            .items_start()
            .gap_3()
            .child(text)
            .children(back)
    }

    fn problem(
        &self,
        project: &Project,
        problem: &ReadProblem,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let (name, title, text): (_, _, SharedString) = match problem {
            ReadProblem::Invalid => (
                "invalid-callout",
                "paseo.json couldn't be parsed",
                "Fix the file on disk, then reload.".into(),
            ),
            ReadProblem::UnknownProject => (
                "project-not-found-callout",
                "This host doesn't have this project",
                "The selected host has no record of this project.".into(),
            ),
            ReadProblem::Unanswered(why) => (
                "read-transport-callout",
                "Couldn't load paseo.json",
                match &**why {
                    "" => "The host didn't respond.".into(),
                    why => why.to_owned().into(),
                },
            ),
            ReadProblem::Failed => (
                "read-failed-callout",
                "Couldn't load paseo.json",
                "Reload to try again.".into(),
            ),
        };
        let name = Name::new(name);
        let root = project.root.clone();
        let action = names::problem_action(&name, 0);
        let reload = TextButton::new(action, "Reload", Look::Outlined)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(move |this, _, _, cx| {
                this.read(root.clone(), cx);
            })));
        let alert = Alert::new(name, (AlertKind::Error, Size::Medium), title, text)
            .actions(vec![reload.into_any_element()]);
        div().pt_2().mb_6().child(alert.draw(window, cx))
    }

    fn removal(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        // It can't be done yet.
        let remove = TextButton::new(names::REMOVE_PROJECT, "Remove", Look::Outlined)
            .disabled(true)
            .draw(self.sizing, window, cx);
        let hint = "Removes this project from Paseo without deleting files on disk";
        let theme = cx.theme();
        let row = row(
            ("Remove project".into(), Some(hint.into())),
            (remove.into_any_element(), Room::Own),
            self.sizing,
            theme,
            window,
        );
        section("Danger zone", rows([row], theme), theme, window)
            .mb_0()
            .named(names::REMOVE_PROJECT_CARD)
    }
}

/// The picture comes first, because it is what fails most often. All of it can be done once more.
async fn save(
    store: &dyn ProjectStore,
    id: &str,
    wanted: Save,
    cx: &AsyncApp,
) -> Result<(), (Part, String)> {
    let of = |part| move |why| (part, why);
    let icon = match wanted.icon {
        None => None,
        Some(NewIcon::Automatic) => Some(None),
        Some(NewIcon::Picture(bytes)) => Some(Some(bytes)),
        Some(NewIcon::From(address)) => {
            let loading = cx.update(|cx| store.load_icon(&address, cx));
            Some(Some(loading.await.map_err(of(Part::Icon))?))
        }
    };
    if let Some(name) = wanted.name {
        let renamed = cx.update(|cx| store.rename(id, name.as_deref(), cx));
        renamed.await.map_err(of(Part::Name))?;
    }
    if let Some(picture) = icon {
        let set = cx.update(|cx| store.set_icon(id, picture.as_deref(), cx));
        set.await.map_err(of(Part::Icon))?;
    }
    Ok(())
}

pub(crate) fn initial_or_mark(name: &str) -> Option<String> {
    initial(name).or_else(|| Some("?".into()))
}

impl Render for ProjectPages {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_open() {
            self.page(window, cx).into_any_element()
        } else {
            let list = self.list(window, cx).named(names::PROJECTS);
            list.into_any_element()
        }
    }
}
