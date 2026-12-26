//! Archiving workspaces: what the user has to agree to before, and how they take it back.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use gpui::{Context, Task, Window};
use paseo_client::Failure;
use paseo_client::workspaces::Archived;
use paseo_git_actions::Archiving;
use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceArchiveWarning};
use paseo_shortcuts::Action;
use paseo_ui::question::{self, Question};
use paseo_ui::toast::{self, Button, Gone, Toast};
use paseo_workspaces::{HostId, Kind, WorkspaceKey, deeper_first, question_before_archiving};

use crate::daemon::Answer;
use crate::names;
use crate::screens::Screens;

/// What a daemon does to archive workspaces.
pub trait ArchivesWorkspaces {
    /// What would be lost if all of these were archived together, by the workspaces.
    fn inspect_archive(
        &self,
        workspaces: Vec<String>,
    ) -> Answer<BTreeMap<String, Vec<WorkspaceArchiveWarning>>>;
    /// The directory hides the workspace at once, and has it back if it is not archived in the end.
    /// Without `force` the daemon does nothing if something would be lost.
    fn archive_workspace(&self, workspace: &str, force: bool) -> Answer<Archived>;
    /// The directory has it back at once, as it was `before`. This may come while
    /// [`Self::archive_workspace`] still goes on.
    fn undo_archive(&self, workspace: &str, before: Box<CreationSnapshotWorkspace>) -> Answer<()>;
}

/// A daemon that is faster than this shows no sign of its work.
const SLOW: Duration = Duration::from_millis(150);
const UNDO_STAYS: Duration = Duration::from_secs(6);
/// A path needs time to read.
const NOTICE_STAYS: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(crate) struct Archives {
    /// What the user wants to archive, until that begins. Only one at a time for each.
    attempts: BTreeMap<WorkspaceKey, Attempt>,
    /// In the order in which they were archived.
    chances: Vec<Chance>,
    count: u64,
    /// The daemon brings them back.
    coming_back: BTreeSet<WorkspaceKey>,
    /// They wait until no chance is offered.
    notices: Vec<String>,
}

enum Attempt {
    /// The daemon looks at what would be lost. The task waits until that is slow.
    Checking(#[expect(dead_code, reason = "it ends with this")] Task<()>),
    Slow,
    /// The user has to agree.
    Asking,
}

/// To take back what was archived together. A workspace is forgotten when the user did, and
/// otherwise once it is not offered any more and the daemon is done.
struct Chance {
    number: u64,
    /// The daemon failed to archive those that are missing.
    archived: Vec<Taken>,
    offer: Option<Offer>,
}

struct Taken {
    /// It stays the same when they join others.
    number: u64,
    key: WorkspaceKey,
    before: Box<CreationSnapshotWorkspace>,
    request: Request,
}

struct Offer {
    toast: toast::Id,
    /// Becomes true when there is not enough time left to read a notice.
    is_ending: bool,
    _ending: Task<()>,
    /// Why some are not archived.
    failure: Option<String>,
    /// What to say of the folders that are still there.
    left_behind: Vec<String>,
    /// To tell again after it.
    late: Vec<String>,
}

impl Offer {
    /// In place of how many there are.
    fn note(&self) -> Option<String> {
        let parts: Vec<_> = self.failure.iter().chain(&self.left_behind).collect();
        (!parts.is_empty()).then(|| {
            let parts: Vec<_> = parts.into_iter().map(String::as_str).collect();
            parts.join("\n")
        })
    }

    fn say(&self, cx: &mut Context<Screens>) {
        let Some(note) = self.note() else {
            return;
        };
        if self.failure.is_some() {
            toast::fail_instead(self.toast, note, cx);
        } else {
            toast::warn_instead(self.toast, note, cx);
        }
    }
}

/// What the user agreed to.
pub(crate) struct Planned {
    pub(crate) key: WorkspaceKey,
    pub(crate) name: String,
    pub(crate) folder: String,
    /// What is lost with it. The daemon archives it all the same if there is something.
    pub(crate) warnings: Vec<WorkspaceArchiveWarning>,
}

/// Why a workspace is not archived.
pub(crate) enum Refused {
    /// Something changed since the daemon looked. With what would be lost now.
    Blocked(Planned),
    Failed(String),
}

/// What came of archiving some together.
#[derive(Default)]
pub(crate) struct Ended {
    /// The chance to take them back, which others can join.
    pub(crate) number: u64,
    pub(crate) refused: Vec<Refused>,
}

enum Request {
    Running,
    Done,
    /// Somebody else took it back.
    Canceled,
}

impl Archives {
    /// Those whose daemon takes its time to look at what would be lost, by their ids.
    pub(crate) fn slow(&self, host: &HostId) -> BTreeSet<String> {
        let attempts = self.attempts.iter();
        let slow = attempts.filter(|(_, attempt)| matches!(attempt, Attempt::Slow));
        let own = slow.filter(|(key, _)| key.host == *host);
        own.map(|(key, _)| key.id.clone()).collect()
    }

    /// Whether the user may take it back, or did and its agents may still be archived.
    pub(crate) fn keeps(&self, key: &WorkspaceKey, is_listed: bool) -> bool {
        let is_away = !is_listed && {
            let mut archived = self.chances.iter().flat_map(|chance| &chance.archived);
            archived.any(|own| own.key == *key)
        };
        is_away || self.coming_back.contains(key)
    }

    fn chance(&mut self, number: u64) -> Option<&mut Chance> {
        self.chances.iter_mut().find(|own| own.number == number)
    }

    pub(crate) fn is_offering(&self) -> bool {
        self.chances.iter().any(|own| own.offer.is_some())
    }
}

impl Screens {
    pub(crate) fn listed(&self, key: &WorkspaceKey) -> Option<&CreationSnapshotWorkspace> {
        self.hosts.workspace(key)
    }

    /// Whether it can be archived as one without Git, unless that goes on already.
    pub(crate) fn can_archive_plain(&self, key: &WorkspaceKey) -> bool {
        let Some(said) = self.listed(key).filter(|said| !is_archiving(said)) else {
            return false;
        };
        // What would be lost with a worktree has to be known.
        let is_known = Kind::from(said.workspace_kind) != Kind::Worktree || {
            let git = said.git_runtime.as_ref().and_then(Option::as_ref);
            git.is_some_and(|git| git.is_dirty.is_some() && git.ahead_of_origin.is_some())
        };
        let can = self.hosts.told(&key.host).workspaces;
        is_known && can.archives && !self.archives.attempts.contains_key(key)
    }

    /// Whether the open workspace can be archived now.
    pub(crate) fn archiving(&self) -> Archiving {
        let open = self.selected.as_ref();
        let Some((key, said)) = open.and_then(|key| Some((key, self.listed(key)?))) else {
            return Archiving::Impossible;
        };
        let attempt = self.archives.attempts.get(key);
        if is_archiving(said) || attempt.is_some() {
            let is_slow = matches!(attempt, Some(Attempt::Slow));
            return Archiving::Running {
                is_shown: is_slow || is_archiving(said),
            };
        }
        match self.hosts.told(&key.host).workspaces.archives {
            true => Archiving::Possible,
            false => Archiving::Impossible,
        }
    }

    /// The window is busy with the press that led here.
    pub(crate) fn archive_soon(&self, key: WorkspaceKey, cx: &mut Context<Self>) {
        let (screens, window) = (cx.weak_entity(), self.window);
        cx.defer(move |cx| {
            // There may be no window any more.
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| {
                    screens.archive(&key, window, cx);
                    screens.show(window, cx);
                })
            });
        });
    }

    /// Archives a workspace, and asks the user before if something would be lost.
    pub(crate) fn archive(
        &mut self,
        key: &WorkspaceKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let said = self.listed(key).filter(|said| !is_archiving(said));
        let Some(name) = said.map(|said| said.name.clone()) else {
            return;
        };
        let told = self.hosts.told(&key.host);
        let Some(daemon) = self.hosts.daemon(&key.host) else {
            return;
        };
        if !told.workspaces.archives || self.archives.attempts.contains_key(key) {
            return;
        }
        if !told.is_connected {
            toast::show_in_sidebar(Toast::error("Host is not connected"), cx);
            return;
        }
        let own = key.clone();
        let slow = cx.spawn_in(window, async move |screens, cx| {
            cx.background_executor().timer(SLOW).await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.archives.attempts.insert(own, Attempt::Slow);
                screens.show(window, cx);
            });
        });
        let attempts = &mut self.archives.attempts;
        attempts.insert(key.clone(), Attempt::Checking(slow));
        let (inspected, key) = (daemon.inspect_archive(vec![key.id.clone()]), key.clone());
        cx.spawn_in(window, async move |screens, cx| {
            let inspected = inspected.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.archives.attempts.remove(&key);
                match inspected {
                    Ok(mut all) => {
                        let warnings = all.remove(&key.id).unwrap_or_default();
                        screens.agree_to_archive(key, name, &warnings, window, cx);
                    }
                    Err(why) => {
                        toast::show_in_sidebar(Toast::error(why.to_string()), cx);
                    }
                }
                screens.show(window, cx);
            });
        })
        .detach();
    }

    /// Goes on at once if there is nothing to ask.
    fn agree_to_archive(
        &mut self,
        key: WorkspaceKey,
        name: String,
        warnings: &[WorkspaceArchiveWarning],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.archives.attempts.contains_key(&key) {
            return;
        }
        let folder = self.listed(&key);
        let folder = folder.and_then(|own| own.workspace_directory.clone());
        let warnings = warnings.to_vec();
        let question = question_before_archiving(&name, &warnings);
        let planned = Planned {
            key,
            name,
            folder: folder.unwrap_or_default(),
            warnings,
        };
        let Some((title, text)) = question else {
            self.begin_archive(planned, window, cx);
            return;
        };
        let key = planned.key.clone();
        self.archives.attempts.insert(key.clone(), Attempt::Asking);
        let agreed = question::ask(Question::new(title, text, "Archive"), window, cx);
        cx.spawn_in(window, async move |screens, cx| {
            let is_agreed = agreed.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.archives.attempts.remove(&key);
                if is_agreed {
                    screens.begin_archive(planned, window, cx);
                }
            });
        })
        .detach();
    }

    fn begin_archive(&mut self, planned: Planned, window: &Window, cx: &mut Context<Self>) {
        let ended = self.archive_together(vec![planned], None, window, cx);
        cx.spawn_in(window, async move |screens, cx| {
            let ended = ended.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                for refused in ended.refused {
                    match refused {
                        Refused::Blocked(own) => {
                            screens.agree_to_archive(own.key, own.name, &own.warnings, window, cx);
                        }
                        Refused::Failed(why) => {
                            toast::show_in_sidebar(Toast::error(why), cx);
                        }
                    }
                }
            });
        })
        .detach();
    }

    /// Archives all of them at once, with one chance to take them back. If the one to `join` is still
    /// offered, they get into it. The task ends when the daemon is done with all of them, and tells
    /// nothing of those that the user took back.
    pub(crate) fn archive_together(
        &mut self,
        mut planned: Vec<Planned>,
        join: Option<u64>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Task<Ended> {
        deeper_first(&mut planned, |own| &own.folder);
        let mut started = vec![];
        let mut archived = vec![];
        for own in planned {
            // Somebody else may have archived it meanwhile.
            let Some(before) = self.listed(&own.key).cloned().map(Box::new) else {
                continue;
            };
            let Some(daemon) = self.hosts.daemon(&own.key.host) else {
                continue;
            };
            let force = !own.warnings.is_empty();
            let done = daemon.archive_workspace(&own.key.id, force);
            self.archives.count += 1;
            let number = self.archives.count;
            archived.push(Taken {
                number,
                key: own.key.clone(),
                before,
                request: Request::Running,
            });
            started.push((number, own, done));
        }
        if started.is_empty() {
            return Task::ready(Ended::default());
        }
        let number = self.offer_to_undo(archived, join, cx);
        // All of them run already, so it is enough to wait for one after the other.
        let running: Vec<_> = started
            .into_iter()
            .map(|(taken, own, done)| {
                cx.spawn_in(window, async move |screens, cx| {
                    let done = done.await;
                    let ended = screens.update(cx, |screens, cx| {
                        screens.finish_archive(taken, own, done, cx)
                    });
                    ended.ok().flatten()
                })
            })
            .collect();
        cx.spawn(async move |_, _| {
            let mut refused = vec![];
            for own in running {
                refused.extend(own.await);
            }
            Ended { number, refused }
        })
    }

    /// Shows the message with the button for these, and says which chance it is.
    fn offer_to_undo(
        &mut self,
        mut archived: Vec<Taken>,
        join: Option<u64>,
        cx: &mut Context<Self>,
    ) -> u64 {
        let chance = join.and_then(|number| self.archives.chance(number));
        let old =
            chance.and_then(|own| Some((own.offer.take()?, std::mem::take(&mut own.archived))));
        let (failure, left_behind) = match old {
            Some((offer, before)) => {
                archived.splice(0..0, before);
                (offer.failure, offer.left_behind)
            }
            None => (None, vec![]),
        };
        if let Some(join) = join {
            self.archives
                .chances
                .retain(|own| own.number != join || !own.archived.is_empty());
        }
        self.archives.count += 1;
        let number = self.archives.count;
        let text = match archived.len() {
            1 => "Workspace archived".to_owned(),
            many => format!("{many} workspaces archived"),
        };
        let offer = self.show_offer(number, text, cx);
        let offer = Offer {
            failure,
            left_behind,
            ..offer
        };
        offer.say(cx);
        self.archives.chances.push(Chance {
            number,
            archived,
            offer: Some(offer),
        });
        number
    }

    fn show_offer(&self, number: u64, text: String, cx: &mut Context<Self>) -> Offer {
        let screens = cx.weak_entity();
        let undo = Button::new(names::UNDO_WORKSPACE_ARCHIVE, "Undo", move |_, _, cx| {
            // Without the screens nobody shows what comes back.
            let _ = screens.update(cx, |screens, cx| screens.undo_archive(number, cx));
        });
        let screens = cx.weak_entity();
        let toast = Toast::new(text)
            .button(undo.shortcut(Action::UndoArchiveWorkspace))
            .named(names::WORKSPACE_ARCHIVED)
            .stays(UNDO_STAYS)
            .when_gone(move |gone, cx| {
                // This can come while the screens show another one.
                cx.defer(move |cx| {
                    let _ = screens.update(cx, |screens, cx| screens.end_offer(number, gone, cx));
                });
            });
        Offer {
            toast: toast::show_in_sidebar(toast, cx),
            is_ending: false,
            _ending: cx.spawn(async move |screens, cx| {
                cx.background_executor()
                    .timer(UNDO_STAYS.saturating_sub(NOTICE_STAYS))
                    .await;
                let _ = screens.update(cx, |screens, _| {
                    let chance = screens.archives.chance(number);
                    if let Some(offer) = chance.and_then(|own| own.offer.as_mut()) {
                        offer.is_ending = true;
                    }
                });
            }),
            failure: None,
            left_behind: vec![],
            late: vec![],
        }
    }

    fn finish_archive(
        &mut self,
        number: u64,
        planned: Planned,
        done: Result<Archived, Failure>,
        cx: &mut Context<Self>,
    ) -> Option<Refused> {
        // If the user took it back, this is no news any more.
        let mut chances = self.archives.chances.iter_mut();
        let (chance, at) = chances.find_map(|chance| {
            let mut archived = chance.archived.iter();
            let at = archived.position(|own| own.number == number)?;
            Some((chance, at))
        })?;
        let own = &mut chance.archived[at];
        let refused = match done {
            Ok(Archived::Done { left_behind }) => {
                own.request = Request::Done;
                if let Some(folder) = left_behind {
                    let text = format!("Workspace archived. Its folder is still on disk: {folder}");
                    match &mut chance.offer {
                        Some(offer) => {
                            if offer.is_ending {
                                offer.late.push(text.clone());
                            }
                            offer.left_behind.push(text);
                            offer.say(cx);
                        }
                        None => self.archives.notices.push(text),
                    }
                }
                None
            }
            Ok(Archived::Canceled) => {
                own.request = Request::Canceled;
                None
            }
            // Something changed since the daemon looked.
            Ok(Archived::Blocked(warnings)) => Some(Refused::Blocked(Planned {
                warnings,
                ..planned
            })),
            Err(why) => Some(Refused::Failed(why.to_string())),
        };
        if refused.is_some() {
            chance.archived.remove(at);
            if chance.archived.is_empty() {
                let number = chance.number;
                self.drop_chance(number, cx);
            }
        }
        self.tell_notices(cx);
        self.forget_archived();
        refused
    }

    /// Says in the message with the button why some are not archived. False if it is not there any
    /// more.
    pub(crate) fn say_with_offer(
        &mut self,
        number: u64,
        failure: String,
        cx: &mut Context<Self>,
    ) -> bool {
        let chance = self.archives.chance(number);
        let Some(offer) = chance.and_then(|own| own.offer.as_mut()) else {
            return false;
        };
        offer.failure = Some(failure);
        offer.say(cx);
        true
    }

    fn drop_chance(&mut self, number: u64, cx: &mut Context<Self>) -> Option<Vec<Taken>> {
        let chances = &mut self.archives.chances;
        let at = chances.iter().position(|own| own.number == number)?;
        let chance = chances.remove(at);
        if let Some(offer) = chance.offer {
            toast::dismiss(offer.toast, cx);
        }
        Some(chance.archived)
    }

    /// The message with the button has gone.
    fn end_offer(&mut self, number: u64, gone: Gone, cx: &mut Context<Self>) {
        let chance = self.archives.chance(number);
        let offer = chance.and_then(|own| own.offer.take());
        self.archives
            .notices
            .extend(offer.into_iter().flat_map(|offer| offer.late));
        self.forget_archived();
        match gone {
            Gone::Dismissed => self.tell_notices(cx),
            // The user can read the other one first.
            Gone::Replaced => {
                let screens = cx.weak_entity();
                toast::when_sidebar_is_quiet(
                    move |cx| {
                        cx.defer(move |cx| {
                            let _ = screens.update(cx, |screens, cx| screens.tell_notices(cx));
                        });
                    },
                    cx,
                );
            }
        }
    }

    fn tell_notices(&mut self, cx: &mut Context<Self>) {
        if self.archives.notices.is_empty() || self.archives.is_offering() {
            return;
        }
        let text = std::mem::take(&mut self.archives.notices).join("\n");
        toast::show_in_sidebar(Toast::warning(text).stays(NOTICE_STAYS), cx);
    }

    /// The tabs of what stays archived are of no use any more, unless somebody else brought it back.
    fn forget_archived(&mut self) {
        let mut over = vec![];
        self.archives.chances.retain_mut(|chance| {
            if chance.offer.is_some() {
                return true;
            }
            let is_done = |own: &mut Taken| !matches!(own.request, Request::Running);
            over.extend(chance.archived.extract_if(.., is_done));
            !chance.archived.is_empty()
        });
        for own in over {
            let is_archived = matches!(own.request, Request::Done);
            if is_archived && self.listed(&own.key).is_none() {
                self.tabs.remove(&own.key);
                self.lists.remove(&own.key);
                self.was_told.remove(&own.key);
                self.failed_setups.forget(&own.key);
            }
        }
    }

    pub(crate) fn offers_undo(&self) -> bool {
        self.archives.chances.iter().any(|own| own.offer.is_some())
    }

    pub(crate) fn undo_last_archive(&mut self, cx: &mut Context<Self>) {
        let mut chances = self.archives.chances.iter().rev();
        let last = chances.find(|own| own.offer.is_some());
        if let Some(number) = last.map(|own| own.number) {
            self.undo_archive(number, cx);
        }
    }

    fn undo_archive(&mut self, number: u64, cx: &mut Context<Self>) {
        let Some(archived) = self.drop_chance(number, cx) else {
            return;
        };
        let undone: Vec<_> = archived
            .into_iter()
            .map(|Taken { key, before, .. }| {
                let daemon = self.hosts.daemon(&key.host);
                let undone = daemon.map(|daemon| daemon.undo_archive(&key.id, before));
                self.archives.coming_back.insert(key.clone());
                cx.spawn(async move |screens, cx| {
                    let undone = match undone {
                        Some(undone) => undone.await.is_ok(),
                        None => false,
                    };
                    let _ =
                        screens.update(cx, |screens, _| screens.archives.coming_back.remove(&key));
                    undone
                })
            })
            .collect();
        cx.spawn(async move |_, cx| {
            let mut is_undone = true;
            for own in undone {
                is_undone &= own.await;
            }
            if !is_undone {
                let toast = Toast::error("Couldn't undo the archive");
                cx.update(|cx| toast::show_in_sidebar(toast, cx));
            }
        })
        .detach();
    }
}

/// The daemon does it already.
pub(crate) fn is_archiving(said: &CreationSnapshotWorkspace) -> bool {
    said.archiving_at.clone().flatten().is_some()
}
