//! Picking out several workspaces in the sidebar, to archive them together.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{App, AsyncWindowContext, Context, Subscription, WeakEntity, Window};
use paseo_protocol::WorkspaceArchiveWarning;
use paseo_ui::overlay;
use paseo_ui::question::{self, Question};
use paseo_ui::toast::{self, Bar, BarEvent, Toast, Use};
use paseo_workspaces::{
    HostId, Selection, ToArchive, WorkspaceKey, question_before_archiving_some,
};

use crate::names;
use crate::screens::Screens;
use crate::workspace_archives::{Ended, Planned, Refused, is_archiving};

/// It is there while the user picks them out.
pub(crate) struct Selecting {
    selection: Selection,
    /// The daemon looks at what would be lost, or the user has to agree. Nothing changes meanwhile.
    is_archiving: bool,
    _escape: Subscription,
}

impl Selecting {
    pub(crate) const fn selection(&self) -> &Selection {
        &self.selection
    }
}

/// What came of asking the user.
enum Next {
    /// They did not agree, or the daemon could not tell what would be lost.
    Stay,
    Archive(Vec<Planned>),
}

impl Screens {
    pub(crate) fn start_selecting(
        &mut self,
        key: &WorkspaceKey,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (screens, own) = (cx.weak_entity(), window.window_handle());
        // Before anything else, or it would stop the agent of the open workspace.
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            let is_ours = event.keystroke.key == "escape" && window.window_handle() == own;
            // A menu or a question over it goes first.
            if !is_ours || overlay::is_open(cx) {
                return;
            }
            let is_heard = screens.update(cx, |screens, cx| {
                let is_heard = screens.is_selecting(window, cx);
                if is_heard {
                    screens.stop_selecting(cx);
                }
                is_heard
            });
            if is_heard.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        self.selecting = Some(Selecting {
            selection: Selection::new(key.clone()),
            is_archiving: false,
            _escape: escape,
        });
    }

    /// Whether the user picks out workspaces in the sidebar right now, and sees it.
    pub(crate) fn is_selecting(&self, window: &Window, cx: &App) -> bool {
        let is_open = |shell: &paseo_ui::shell::Shell, _: &App| shell.is_sidebar_open(window);
        self.selecting.is_some() && self.shell.read_with(cx, is_open).unwrap_or(false)
    }

    /// Picks the workspace or puts it back, or picks everything `up_to` it of these.
    pub(crate) fn pick(&mut self, key: &WorkspaceKey, up_to: Option<&[WorkspaceKey]>) {
        let Some(own) = self.selecting.as_mut().filter(|own| !own.is_archiving) else {
            return;
        };
        match up_to {
            Some(visible) => own.selection.extend_to(key, visible),
            None => own.selection.toggle(key),
        }
    }

    fn stop_selecting(&mut self, cx: &mut Context<Self>) {
        if self.selecting.take_if(|own| !own.is_archiving).is_some() {
            self.show_soon(cx);
        }
    }

    /// Forgets what is gone, and brings the bar up to date.
    pub(crate) fn follow_selection(&mut self, cx: &mut Context<Self>) {
        let mut selecting = self.selecting.take();
        if let Some(own) = &mut selecting {
            own.selection.keep(|key| self.listed(key).is_some());
        }
        self.selecting = selecting;
        let bar = self.selecting.as_ref().map(|own| {
            let count = own.selection.picked().len();
            let (screens, window) = (cx.weak_entity(), self.window);
            Bar {
                name: names::SELECTION,
                text: (names::SELECTION_COUNT, format!("{count} selected").into()),
                button: (names::SELECTION_ARCHIVE, "Archive".into()),
                state: match own.is_archiving {
                    true => Use::Running,
                    false if count == 0 => Use::Disabled,
                    false => Use::Ready,
                },
                close: (names::SELECTION_EXIT, "Exit selection".into()),
                hear: Rc::new(move |event, cx| {
                    let screens = screens.clone();
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            screens.update(cx, |screens, cx| match event {
                                BarEvent::Pressed => screens.archive_selected(window, cx),
                                BarEvent::Closed | BarEvent::Hidden => screens.stop_selecting(cx),
                            })
                        });
                    });
                }),
            }
        });
        toast::keep_in_sidebar(bar, cx);
    }

    /// Archives all that are picked, and asks the user once if something would be lost.
    pub(crate) fn archive_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = self.selecting.as_ref().filter(|own| !own.is_archiving) else {
            return;
        };
        let picked = own.selection.picked();
        if picked.is_empty() {
            return;
        }
        let picked = picked.iter().filter_map(|key| {
            let said = self.listed(key).filter(|said| !is_archiving(said))?;
            Some(Planned {
                key: key.clone(),
                name: said.name.clone(),
                folder: said.workspace_directory.clone().unwrap_or_default(),
                warnings: vec![],
            })
        });
        let picked: Vec<_> = picked.collect();
        if picked.is_empty() {
            self.stop_selecting(cx);
            return;
        }
        let is_away = |own: &Planned| !self.hosts.told(&own.key.host).is_connected;
        if picked.iter().any(is_away) {
            toast::show_in_sidebar(Toast::error("Host is not connected"), cx);
            return;
        }
        if let Some(own) = &mut self.selecting {
            own.is_archiving = true;
        }
        cx.spawn_in(window, async move |screens, cx| {
            // Without the screens there is nobody left to ask or to tell.
            let _ = archive_all(picked, &screens, cx).await;
        })
        .detach();
        self.show_soon(cx);
    }

    fn tell_failures(&mut self, number: u64, failures: &[String], cx: &mut Context<Self>) {
        let text = match failures {
            [] => return,
            [own] => own.clone(),
            many => format!("Failed to archive {} workspaces", many.len()),
        };
        if self.say_with_offer(number, text.clone(), cx) {
            return;
        }
        let toast = Toast::error(text);
        // The user could not take back what a newer message offers, if this took its place.
        if self.archives.is_offering() {
            toast::show(toast, cx);
        } else {
            toast::show_in_sidebar(toast, cx);
        }
    }
}

async fn archive_all(
    picked: Vec<Planned>,
    screens: &WeakEntity<Screens>,
    cx: &mut AsyncWindowContext,
) -> gpui::Result<()> {
    let next = look_and_ask(picked, screens, cx).await?;
    let started = screens.update_in(cx, |screens, window, cx| {
        let started = match next {
            Next::Stay => {
                if let Some(own) = &mut screens.selecting {
                    own.is_archiving = false;
                }
                None
            }
            Next::Archive(planned) => {
                screens.selecting = None;
                Some(screens.archive_together(planned, None, window, cx))
            }
        };
        screens.show(window, cx);
        started
    })?;
    let Some(started) = started else {
        return Ok(());
    };
    let Ended { number, refused } = started.await;
    let (mut blocked, mut failed) = (vec![], vec![]);
    for own in refused {
        match own {
            Refused::Blocked(own) => blocked.push(own),
            Refused::Failed(why) => failed.push(why),
        }
    }
    screens.update(cx, |screens, cx| screens.tell_failures(number, &failed, cx))?;
    // They are back in the list. The user has to know what would be lost now.
    if blocked.is_empty() || !ask(&blocked, cx).await? {
        return Ok(());
    }
    let again = screens.update_in(cx, |screens, window, cx| {
        screens.archive_together(blocked, Some(number), window, cx)
    })?;
    let Ended { number, refused } = again.await;
    let failed: Vec<_> = refused
        .into_iter()
        .map(|own| match own {
            Refused::Failed(why) => why,
            Refused::Blocked(own) => {
                let first = own.warnings.first();
                first.map_or_else(String::new, |own| own.message.clone())
            }
        })
        .collect();
    screens.update(cx, |screens, cx| screens.tell_failures(number, &failed, cx))
}

/// Each daemon has to look at all of its own at once: a folder that two of them share is only
/// deleted with the last one.
async fn look_and_ask(
    mut picked: Vec<Planned>,
    screens: &WeakEntity<Screens>,
    cx: &mut AsyncWindowContext,
) -> gpui::Result<Next> {
    let mut ids = BTreeMap::<HostId, Vec<String>>::new();
    for own in &picked {
        let key = own.key.clone();
        ids.entry(key.host).or_default().push(key.id);
    }
    let inspected: Vec<_> = screens.update(cx, |screens, _| {
        let asked = ids.into_iter().filter_map(|(host, ids)| {
            let answer = screens.hosts.daemon(&host)?.inspect_archive(ids);
            Some((host, answer))
        });
        asked.collect()
    })?;
    // All of them run already, so it is enough to wait for one after the other.
    for (host, answer) in inspected {
        let mut lost = match answer.await {
            Ok(lost) => lost,
            Err(why) => {
                cx.update(|_, cx| toast::show_in_sidebar(Toast::error(why.to_string()), cx))?;
                return Ok(Next::Stay);
            }
        };
        for own in picked.iter_mut().filter(|own| own.key.host == host) {
            own.warnings = lost.remove(&own.key.id).unwrap_or_default();
        }
    }
    Ok(match ask(&picked, cx).await? {
        true => Next::Archive(picked),
        false => Next::Stay,
    })
}

/// Whether they can be archived. The user is only asked if something would be lost.
async fn ask(planned: &[Planned], cx: &mut AsyncWindowContext) -> gpui::Result<bool> {
    let all: Vec<_> = planned
        .iter()
        .map(|own| ToArchive {
            name: &own.name,
            warnings: &own.warnings as &[WorkspaceArchiveWarning],
        })
        .collect();
    let Some((title, text)) = question_before_archiving_some(&all) else {
        return Ok(true);
    };
    let agreed =
        cx.update(|window, cx| question::ask(Question::new(title, text, "Archive"), window, cx))?;
    Ok(agreed.await)
}
