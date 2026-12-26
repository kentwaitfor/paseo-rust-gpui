//! What the user can do with a link in a text. All kinds of texts come here.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Point, Subscription, Window};
use paseo_content::links::{Address, FileTarget, Lead, Mentioned, Search, mentioned};
use paseo_ui::file_actions::OpenFileAction;
use paseo_ui::link_menu::{LinkAction, LinkGoal, link_menu};
use paseo_ui::menu::{Menu, MenuEvent};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{OpensIn, WorkspaceKey};

use crate::links::{Around, Goal, Text};
use crate::screens::Screens;
use crate::terminals::copy;

/// A link, and where in the window it was pressed.
#[derive(Debug, Clone)]
pub(crate) struct PressedLink {
    pub(crate) lead: Lead,
    pub(crate) url: String,
    pub(crate) at: Point<Pixels>,
}

pub(crate) struct LinkMenu {
    menu: Entity<Menu<LinkAction>>,
    _events: Subscription,
}

impl LinkMenu {
    pub(crate) fn view(&self) -> Entity<Menu<LinkAction>> {
        self.menu.clone()
    }
}

/// A file or folder of the workspace, or elsewhere on the computer with it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Named {
    path: String,
    is_folder: bool,
}

/// What the daemon knows of it. The menu opens before.
enum Looked {
    /// The user chose these in the meantime.
    NotYet(Vec<OpenFileAction>),
    Found(Named),
    Nothing,
}

#[derive(Clone)]
enum Link {
    Address(String),
    File {
        lead: FileLead,
        around: Around,
        workspace: WorkspaceKey,
        looked: Rc<RefCell<Looked>>,
    },
}

#[derive(Clone)]
enum FileLead {
    Known(FileTarget),
    LookFor(Search),
}

impl FileLead {
    const fn target(&self) -> &FileTarget {
        match self {
            Self::Known(target) => target,
            Self::LookFor(search) => &search.target,
        }
    }
}

impl Screens {
    /// Nothing opens for what leads nowhere.
    pub(crate) fn open_link_menu(
        &mut self,
        PressedLink { lead, url, at }: &PressedLink,
        around: Around,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lead = match lead.clone() {
            Lead::Nowhere => return,
            Lead::Outside => {
                let opens_in_tab = self.selected.is_some() && self.browsing.is_possible(cx);
                let (goal, url) = match Address::of(url) {
                    Address::Web(url) => (LinkGoal::Web { opens_in_tab }, url),
                    Address::Program { url, .. } => (LinkGoal::Program, url),
                    Address::Internal { url, .. } => (LinkGoal::Paseo, url),
                    Address::Blocked | Address::None => return,
                };
                let title = url.clone();
                self.show_link_menu(title, &goal, Link::Address(url), *at, window, cx);
                return;
            }
            Lead::File(target) => FileLead::Known(target),
            Lead::LookFor(search) => FileLead::LookFor(search),
        };
        let written = written(lead.target(), around.folder());
        let Some((written, workspace)) = written.zip(self.selected.clone()) else {
            return;
        };
        let goal = self.goal_of_file(&written, cx);
        let looked = Rc::new(RefCell::new(Looked::NotYet(vec![])));
        let link = Link::File {
            lead: lead.clone(),
            around: around.clone(),
            workspace,
            looked: looked.clone(),
        };
        self.show_link_menu(written.path, &goal, link.clone(), *at, window, cx);
        self.look_for_link(lead, around, link, window, cx);
    }

    fn show_link_menu(
        &mut self,
        title: String,
        goal: &LinkGoal,
        link: Link,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(LinkMenu { menu, .. }) = self.link_menu.take() {
            menu.update(cx, |menu, cx| menu.close(window, cx));
        }
        let menu = cx.new(|cx| link_menu(title.into(), goal, cx));
        let _events = cx.subscribe_in(&menu, window, move |screens, _, event, window, cx| {
            if let MenuEvent::Chosen(action) = event {
                screens.do_with_link(&link, *action, window, cx);
            }
        });
        menu.update(cx, |menu, cx| menu.open_at(at, window, cx));
        self.link_menu = Some(LinkMenu { menu, _events });
        cx.notify();
    }

    fn goal_of_file(&mut self, file: &Named, cx: &mut Context<Self>) -> LinkGoal {
        let mut offers = self.offers_of(&file.path, cx);
        if file.is_folder {
            offers.downloads = false;
            offers.opens_in_default_app = false;
            return LinkGoal::Folder(offers);
        }
        let has_side = self.has_panes();
        LinkGoal::File { offers, has_side }
    }

    /// The menu then offers what fits to what is really there.
    fn look_for_link(
        &mut self,
        lead: FileLead,
        around: Around,
        link: Link,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let menu = self.link_menu.as_ref().map(LinkMenu::view);
        // As in the original, files of all texts are looked for in folders below.
        let around = Around {
            text: Text::Chat,
            ..around
        };
        let place = match &lead {
            FileLead::LookFor(search) => Some(self.find_file(search, &around, cx)),
            FileLead::Known(_) => None,
        };
        cx.spawn_in(window, async move |screens, cx| {
            let target = match (lead, place) {
                (FileLead::LookFor(search), Some(place)) => {
                    let place = place.await.zip(around.folder());
                    place.map(|(path, folder)| search.found(folder, &path))
                }
                (lead, _) => Some(lead.target().clone()),
            };
            let goal = match target {
                Some(target) => {
                    let goal = screens.update(cx, |screens, cx| screens.goal(target, &around, cx));
                    match goal {
                        Ok(goal) => goal.await,
                        Err(_) => return,
                    }
                }
                None => None,
            };
            let named = goal.and_then(|goal| match goal {
                Goal::File(target) => match mentioned(&target.path, around.folder())? {
                    Mentioned::File(path) => Some(Named {
                        path,
                        is_folder: false,
                    }),
                    Mentioned::Folder(_) => None,
                },
                Goal::Folder(path) => Some(Named {
                    path,
                    is_folder: true,
                }),
            });
            // There may be no window any more.
            let _ = screens.update_in(cx, |screens, window, cx| {
                if let Some((menu, named)) = menu.zip(named.as_ref()) {
                    let entries = screens.goal_of_file(named, cx).entries();
                    menu.update(cx, |menu, cx| menu.show(entries, cx));
                }
                screens.found_link(&link, named, window, cx);
            });
        })
        .detach();
    }

    fn found_link(
        &mut self,
        link: &Link,
        named: Option<Named>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Link::File { looked, .. } = link else {
            return;
        };
        let known = named.map_or(Looked::Nothing, Looked::Found);
        if let Looked::NotYet(chosen) = looked.replace(known) {
            for action in chosen {
                self.do_with_link(link, LinkAction::File(action), window, cx);
            }
        }
    }

    fn do_with_link(
        &mut self,
        link: &Link,
        action: LinkAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (link, action) {
            (Link::Address(url), LinkAction::OpenInTab) => {
                self.new_browser(Some(url), window, cx);
            }
            (Link::Address(url), LinkAction::Open) => self.follow_link(url, window, cx),
            (Link::Address(url), LinkAction::Copy) => copy(url, "Link", cx),
            (Link::File { lead, around, .. }, LinkAction::Open | LinkAction::OpenToSide) => {
                let place = (action == LinkAction::OpenToSide).then_some(OpensIn::Side);
                match lead.clone() {
                    FileLead::Known(file) => {
                        self.open_mentioned_in(place, file, around.clone(), cx);
                    }
                    FileLead::LookFor(search) => {
                        self.open_found_in(place, search, around.clone(), cx);
                    }
                }
            }
            (
                Link::File {
                    lead,
                    workspace,
                    looked,
                    ..
                },
                LinkAction::File(action),
            ) => {
                let path = match &mut *looked.borrow_mut() {
                    Looked::NotYet(chosen) => return chosen.push(action),
                    Looked::Found(named) => named.path.clone(),
                    Looked::Nothing => {
                        let text = format!("No file found for {}", lead.target().raw.trim());
                        toast::show(Toast::error(text), cx);
                        return;
                    }
                };
                // The path starts at the folder of that one.
                if self.selected.as_ref() == Some(workspace) {
                    self.do_with_file(&path, action, window, cx);
                }
            }
            // The menu has no such entries.
            (Link::Address(_), LinkAction::OpenToSide | LinkAction::File(_))
            | (Link::File { .. }, LinkAction::OpenInTab | LinkAction::Copy) => {}
        }
    }
}

/// What it says before anybody has looked.
fn written(target: &FileTarget, folder: Option<&str>) -> Option<Named> {
    let is_folder = target.raw.ends_with('/');
    Some(match mentioned(&target.path, folder)? {
        Mentioned::File(path) => Named { path, is_folder },
        Mentioned::Folder(path) => Named {
            path,
            is_folder: true,
        },
    })
}
