//! Programs of this device that open what a daemon on it has.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, SharedString, Subscription, Task};
use paseo_client::files::ReadFile;
use paseo_editors::{Offer, Preference, Request, editor, file_manager};
use paseo_editors_view::{FAILED, OpenButton, OpenEvent, Opens, Shown};
use paseo_references::Place;
use paseo_ui::file_drag::Origin;
use paseo_ui::leaving;
use paseo_ui::storage::storage;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces_view::NearFiles;

use crate::attached_file::origin;
use crate::download::download;
use crate::screens::Screens;

/// Seconds after which programs are looked for again.
const FRESH: i64 = 60;

/// What this device does with the programs on it.
pub trait Programs {
    /// Those that are there. Some only open certain workspaces, and come only with one of them. `None`
    /// if nobody could look.
    fn offered(&self, workspace: Option<String>, cx: &App) -> Task<Option<Vec<Offer>>>;
    /// `program` is the ID of an [`Offer`]. A failure is for the user to read.
    fn open(&self, program: &str, request: Request, cx: &App) -> Task<Result<(), String>>;
    /// Opens a file in the program that the system has for it.
    fn open_by_default(&self, path: String, cx: &App) -> Task<Result<(), String>>;
}

/// What the explorer offers for files and folders.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Near {
    pub(crate) editor: Option<SharedString>,
    pub(crate) file_manager: Option<SharedString>,
    /// A file can open in a pane at the side.
    pub(crate) has_panes: bool,
    /// A file can go to a chat.
    pub(crate) has_chat: bool,
    /// From where files can be dragged into a chat. On a phone they can't.
    pub(crate) origin: Option<Origin>,
}

#[derive(Default)]
struct Known {
    offers: Vec<Offer>,
    /// The second at which somebody looked last.
    at: Option<i64>,
    looking: Option<Task<()>>,
}

/// Where the user goes on in another program.
pub(crate) struct Elsewhere {
    programs: Option<Rc<dyn Programs>>,
    /// By the workspaces that they are for.
    known: BTreeMap<Option<String>, Known>,
    pub(crate) button: Entity<OpenButton>,
    _pressed: Subscription,
}

impl Elsewhere {
    pub(crate) fn new(cx: &mut Context<Screens>) -> Self {
        let button = cx.new(OpenButton::new);
        Self {
            programs: None,
            known: BTreeMap::new(),
            _pressed: cx.subscribe(&button, Screens::hear_open_button),
            button,
        }
    }
}

impl Screens {
    /// Without them, nothing is opened outside of the app.
    pub fn use_programs(&mut self, programs: Rc<dyn Programs>, cx: &mut Context<Self>) {
        self.elsewhere.programs = Some(programs);
        self.show_soon(cx);
    }

    /// The open workspace is on this device.
    fn is_near(&self) -> bool {
        self.told().workspaces.opens_folders && self.folder().is_some()
    }

    /// What is known of the programs, also if somebody looks for them again now.
    fn offers_for(&mut self, workspace: Option<String>, cx: &mut Context<Self>) -> Vec<Offer> {
        let programs = self.elsewhere.programs.clone();
        let Some(programs) = programs.filter(|_| self.is_near()) else {
            return vec![];
        };
        let now = (self.clock)(cx).timestamp().as_second();
        let known = self.elsewhere.known.entry(workspace.clone()).or_default();
        let is_fresh = known.at.is_some_and(|at| (at..at + FRESH).contains(&now));
        if !is_fresh && known.looking.is_none() {
            let offered = programs.offered(workspace.clone(), cx);
            known.looking = Some(cx.spawn(async move |screens, cx| {
                let offers = offered.await;
                let _ = screens.update(cx, |screens, cx| {
                    let known = screens.elsewhere.known.entry(workspace).or_default();
                    known.looking = None;
                    known.at = Some(now);
                    if let Some(offers) = offers {
                        known.offers = offers;
                    }
                    screens.show_soon(cx);
                });
            }));
        }
        known.offers.clone()
    }

    /// A workspace without a project has none.
    fn preference(&self) -> Option<Preference> {
        let (host, own) = (self.host()?, self.workspace()?);
        Some(Preference::new(&host.0, own.project_id.as_deref()?))
    }

    fn wanted_program(&self, cx: &App) -> Option<String> {
        let kept = storage(cx);
        self.preference()?.read(|name| kept.read(name))
    }

    /// The file in front.
    fn open_place(&self) -> Option<Place> {
        let (key, path) = self.shown_file()?;
        let lines = self.tabs.get(&key).and_then(|tabs| tabs.lines(&path));
        let line = |line: u64| NonZeroU32::new(u32::try_from(line).ok()?);
        Some(Place {
            path,
            first_line: lines.and_then(|lines| line(lines.start)),
            last_line: lines.and_then(|lines| line(lines.end?)),
        })
    }

    pub(crate) fn show_open_button(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder().filter(|folder| folder.starts_with('/'));
        let shown = folder.map(String::from).map(|folder| {
            let place = self.open_place();
            let repository = self.explorer().and_then(|pane| pane.read(cx).repository());
            let page =
                repository.and_then(|repository| repository.read(cx).page(&folder, place.as_ref()));
            let file = place.and_then(|place| place.whole(&folder));
            let name = |file: String| {
                file.rsplit('/')
                    .find(|part| !part.is_empty())
                    .map(Into::into)
            };
            Shown {
                programs: self.offers_for(Some(folder), cx),
                page,
                wanted: self.wanted_program(cx),
                file: file.and_then(name),
            }
        });
        let shown = shown.unwrap_or_default();
        let button = &self.elsewhere.button;
        button.update(cx, |button, cx| button.show(shown, cx));
    }

    /// What menus of files offer. These programs are for any workspace, as in Paseo.
    pub(crate) fn near(&mut self, cx: &mut Context<Self>) -> Near {
        let offers = self.offers_for(None, cx);
        let label = |offer: &Offer| SharedString::from(offer.label);
        Near {
            editor: editor(&offers, self.wanted_program(cx).as_deref()).map(label),
            file_manager: file_manager(&offers).map(label),
            has_panes: self.has_panes(),
            has_chat: self.has_near_chat(),
            origin: self
                .selected
                .as_ref()
                .filter(|_| !cfg!(target_os = "ios"))
                .map(origin),
        }
    }

    pub(crate) fn near_files(&mut self, cx: &mut Context<Self>) -> NearFiles {
        NearFiles {
            file_manager: self.near(cx).file_manager,
            opens_by_default: self.elsewhere.programs.is_some() && self.is_near(),
        }
    }

    fn hear_open_button(
        &mut self,
        button: Entity<OpenButton>,
        event: &OpenEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            OpenEvent::Prefer(id) => {
                if let Some(preference) = self.preference() {
                    storage(cx).write(preference.key(), id);
                    self.show_soon(cx);
                }
            }
            OpenEvent::Open(Opens::Page(address)) => {
                // It is a page of the forge.
                let _ = leaving::open(address, cx);
            }
            OpenEvent::Open(Opens::Program(id)) => {
                let Some(folder) = self.folder().map(String::from) else {
                    return;
                };
                let place = self.open_place();
                let file = place.as_ref().and_then(|place| place.whole(&folder));
                let request = Request {
                    workspace: folder,
                    line: place
                        .filter(|_| file.is_some())
                        .and_then(|own| own.first_line),
                    file,
                    column: None,
                };
                let Some(programs) = &self.elsewhere.programs else {
                    return;
                };
                let opened = programs.open(id, request, cx);
                button.update(cx, |button, cx| button.set_opening(true, cx));
                cx.spawn(async move |_, cx| {
                    let opened = opened.await;
                    button.update(cx, |button, cx| button.set_opening(false, cx));
                    complain(opened, FAILED, cx);
                })
                .detach();
            }
        }
    }

    /// Shows a file or folder in the program for that. `path` is all of it.
    pub(crate) fn reveal_elsewhere(&mut self, path: String, cx: &mut Context<Self>) {
        let offers = self.offers_for(None, cx);
        let program = file_manager(&offers).map(|offer| offer.id);
        self.open_in(program, Some(path), None, "Failed to reveal entry", cx);
    }

    /// Opens a folder of the open workspace in the editor that the user wants. `path` is all of it.
    pub(crate) fn edit_folder(&mut self, path: String, cx: &mut Context<Self>) {
        let offers = self.offers_for(None, cx);
        let program = editor(&offers, self.wanted_program(cx).as_deref()).map(|offer| offer.id);
        self.open_in(program, None, Some(path), "Couldn't open folder", cx);
    }

    fn open_in(
        &self,
        program: Option<&str>,
        file: Option<String>,
        folder: Option<String>,
        failed: &'static str,
        cx: &Context<Self>,
    ) {
        let Some((program, programs)) = program.zip(self.elsewhere.programs.as_ref()) else {
            return;
        };
        let Some(workspace) = folder.or_else(|| self.folder().map(String::from)) else {
            return;
        };
        let request = Request {
            workspace,
            file,
            line: None,
            column: None,
        };
        let opened = programs.open(program, request, cx);
        cx.spawn(async move |_, cx| complain(opened.await, failed, cx))
            .detach();
    }

    pub(crate) fn open_by_default(&self, path: &str, cx: &Context<Self>) {
        if let Some(programs) = &self.elsewhere.programs {
            let opened = programs.open_by_default(path.to_owned(), cx);
            let failed = "Couldn't open the file in its default app";
            cx.spawn(async move |_, cx| complain(opened.await, failed, cx))
                .detach();
        }
    }

    /// Of the open workspace.
    pub(crate) fn download_file(&self, path: &str, cx: &mut Context<Self>) {
        let file = ReadFile::named(path, self.folder());
        if let Some((file, daemon)) = file.zip(self.daemon_here()) {
            download(file, &**daemon, cx);
        }
    }
}

fn complain(opened: Result<(), String>, failed: &str, cx: &mut gpui::AsyncApp) {
    if let Err(why) = opened {
        let text = if why.is_empty() {
            failed.to_owned()
        } else {
            why
        };
        cx.update(|cx| toast::show(Toast::error(text), cx));
    }
}
