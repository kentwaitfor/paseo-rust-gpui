//! Archiving a workspace: what the user has to agree to before, and how they take it back.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use gpui::{Context, Task, Window};
use paseo_client::Failure;
use paseo_client::workspaces::Archived;
use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceArchiveWarning};
use paseo_ui::question::{self, Question};
use paseo_ui::shortcut::Shortcut;
use paseo_ui::toast::{self, Button, Gone, Toast};
use paseo_workspaces::{WorkspaceKey, question_before_archiving};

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

/// To take an archive back. It is forgotten when the user did, and otherwise once it is not offered
/// any more and the daemon is done.
struct Chance {
    number: u64,
    key: WorkspaceKey,
    before: Box<CreationSnapshotWorkspace>,
    request: Request,
    offer: Option<Offer>,
}

struct Offer {
    toast: toast::Id,
    /// Becomes true when there is not enough time left to read a notice.
    is_ending: bool,
    _ending: Task<()>,
    /// To tell again after it.
    late: Option<String>,
}

enum Request {
    Running,
    Done,
    /// Somebody else took it back.
    Canceled,
}

impl Archives {
    /// Those whose daemon takes its time to look at what would be lost, by their ids.
    pub(crate) fn slow(&self) -> BTreeSet<String> {
        let attempts = self.attempts.iter();
        let slow = attempts.filter(|(_, attempt)| matches!(attempt, Attempt::Slow));
        slow.map(|(key, _)| key.id.clone()).collect()
    }

    /// Whether the user may take it back, or did and its agents may still be archived.
    pub(crate) fn keeps(&self, key: &WorkspaceKey, is_listed: bool) -> bool {
        let is_away = !is_listed && self.chances.iter().any(|own| own.key == *key);
        is_away || self.coming_back.contains(key)
    }

    fn chance(&mut self, number: u64) -> Option<&mut Chance> {
        self.chances.iter_mut().find(|own| own.number == number)
    }

    fn is_offering(&self) -> bool {
        self.chances.iter().any(|own| own.offer.is_some())
    }
}

impl Screens {
    fn listed(&self, key: &WorkspaceKey) -> Option<&CreationSnapshotWorkspace> {
        let is_here = self.told.host.as_deref() == Some(&*key.host.0);
        let own = self.told.directory.workspaces.get(&key.id);
        own.filter(|_| is_here)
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
        if !self.told.workspaces.archives || self.archives.attempts.contains_key(key) {
            return;
        }
        if !self.told.is_connected {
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
        let (inspected, key) = (
            self.daemon.inspect_archive(vec![key.id.clone()]),
            key.clone(),
        );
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
        let Some((title, text)) = question_before_archiving(&name, warnings) else {
            self.begin_archive(key, name, false, window, cx);
            return;
        };
        self.archives.attempts.insert(key.clone(), Attempt::Asking);
        let agreed = question::ask(Question::new(title, text, "Archive"), window, cx);
        cx.spawn_in(window, async move |screens, cx| {
            let is_agreed = agreed.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.archives.attempts.remove(&key);
                if is_agreed {
                    screens.begin_archive(key, name, true, window, cx);
                }
            });
        })
        .detach();
    }

    fn begin_archive(
        &mut self,
        key: WorkspaceKey,
        name: String,
        force: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        // Somebody else may have archived it meanwhile.
        let Some(before) = self.listed(&key).cloned().map(Box::new) else {
            return;
        };
        let done = self.daemon.archive_workspace(&key.id, force);
        self.archives.count += 1;
        let number = self.archives.count;
        let offer = Some(self.offer_undo(number, cx));
        self.archives.chances.push(Chance {
            number,
            key,
            before,
            request: Request::Running,
            offer,
        });
        cx.spawn_in(window, async move |screens, cx| {
            let done = done.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.finish_archive(number, name, done, window, cx);
            });
        })
        .detach();
    }

    fn offer_undo(&self, number: u64, cx: &mut Context<Self>) -> Offer {
        let screens = cx.weak_entity();
        let undo = Button::new(names::UNDO_WORKSPACE_ARCHIVE, "Undo", move |_, _, cx| {
            // Without the screens nobody shows what comes back.
            let _ = screens.update(cx, |screens, cx| screens.undo_archive(number, cx));
        });
        let screens = cx.weak_entity();
        let toast = Toast::new("Workspace archived")
            .button(undo.shortcut(Shortcut::same("Z")))
            .named(names::ARCHIVED)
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
            late: None,
        }
    }

    fn finish_archive(
        &mut self,
        number: u64,
        name: String,
        done: Result<Archived, Failure>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // If the user took it back, this is no news any more.
        let Some(chance) = self.archives.chance(number) else {
            return;
        };
        match done {
            Ok(Archived::Done { left_behind }) => {
                chance.request = Request::Done;
                if let Some(folder) = left_behind {
                    let text = format!("Workspace archived. Its folder is still on disk: {folder}");
                    match &mut chance.offer {
                        Some(offer) => {
                            offer.late = offer.is_ending.then(|| text.clone());
                            toast::warn_instead(offer.toast, text, cx);
                        }
                        None => {
                            self.archives.notices.push(text);
                            self.tell_notices(cx);
                        }
                    }
                }
                self.forget_archived();
            }
            Ok(Archived::Canceled) => {
                chance.request = Request::Canceled;
                self.forget_archived();
            }
            Ok(Archived::Blocked(warnings)) => {
                // Something changed since the daemon looked.
                if let Some(key) = self.drop_chance(number, cx) {
                    self.agree_to_archive(key, name, &warnings, window, cx);
                }
            }
            Err(why) => {
                self.drop_chance(number, cx);
                toast::show_in_sidebar(Toast::error(why.to_string()), cx);
            }
        }
    }

    fn drop_chance(&mut self, number: u64, cx: &mut Context<Self>) -> Option<WorkspaceKey> {
        let chances = &mut self.archives.chances;
        let at = chances.iter().position(|own| own.number == number)?;
        let chance = chances.remove(at);
        if let Some(offer) = chance.offer {
            toast::dismiss(offer.toast, cx);
        }
        Some(chance.key)
    }

    /// The message with the button has gone.
    fn end_offer(&mut self, number: u64, gone: Gone, cx: &mut Context<Self>) {
        let chance = self.archives.chance(number);
        let offer = chance.and_then(|own| own.offer.take());
        self.archives
            .notices
            .extend(offer.and_then(|offer| offer.late));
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
        let chances = std::mem::take(&mut self.archives.chances);
        let is_over =
            |own: &Chance| own.offer.is_none() && !matches!(own.request, Request::Running);
        let (over, open) = chances.into_iter().partition(is_over);
        self.archives.chances = open;
        for chance in over {
            let is_archived = matches!(chance.request, Request::Done);
            if is_archived && self.listed(&chance.key).is_none() {
                self.tabs.remove(&chance.key);
                self.lists.remove(&chance.key);
            }
        }
    }

    pub(crate) fn undo_last_archive(&mut self, cx: &mut Context<Self>) {
        let mut chances = self.archives.chances.iter().rev();
        let last = chances.find(|own| own.offer.is_some());
        if let Some(number) = last.map(|own| own.number) {
            self.undo_archive(number, cx);
        }
    }

    fn undo_archive(&mut self, number: u64, cx: &mut Context<Self>) {
        let Some(before) = self.archives.chance(number).map(|own| own.before.clone()) else {
            return;
        };
        let Some(key) = self.drop_chance(number, cx) else {
            return;
        };
        let undone = self.daemon.undo_archive(&key.id, before);
        self.archives.coming_back.insert(key.clone());
        cx.spawn(async move |screens, cx| {
            let undone = undone.await;
            let _ = screens.update(cx, |screens, cx| {
                screens.archives.coming_back.remove(&key);
                if undone.is_err() {
                    toast::show_in_sidebar(Toast::error("Couldn't undo the archive"), cx);
                }
            });
        })
        .detach();
    }
}

/// The daemon does it already.
fn is_archiving(said: &CreationSnapshotWorkspace) -> bool {
    said.archiving_at.clone().flatten().is_some()
}
