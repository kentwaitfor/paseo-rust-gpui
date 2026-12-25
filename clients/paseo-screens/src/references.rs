//! The repository of the agent whose chat is to see, and its issues and pull requests.

use gpui::{App, Context, Task, Window};
use paseo_composer_view::Repository;

use crate::daemon::Hear;
use crate::screens::Screens;

/// A folder whose repository somebody looks at.
pub(crate) struct Followed {
    folder: String,
    remote: Option<String>,
    /// The last one that the daemon told, also while nobody wants to know it.
    forge: Option<String>,
    _remote: Task<()>,
    follows_forge: Option<Task<()>>,
}

impl Screens {
    /// What the box of an agent knows of its repository.
    pub(crate) fn repository(&self, agent: &str) -> Repository {
        let folder = self.agent(agent).map(|agent| agent.said.cwd.trim());
        let folder = folder.unwrap_or_default();
        let known = self.boxes.repository.as_ref();
        let known = known.filter(|known| known.folder == folder);
        Repository {
            host: self.told.host.clone().unwrap_or_default(),
            folder: folder.into(),
            remote: known.and_then(|known| known.remote.clone()),
            forge: known.and_then(|known| known.forge.clone()),
            is_connected: self.told.is_connected,
        }
    }

    /// Follows the repository of this agent and no other. Where it is hosted only counts while the
    /// box shows something of it.
    pub(crate) fn follow_repository(&mut self, agent: &str, cx: &mut Context<Self>) {
        if self.shown_agent().as_deref() != Some(agent) {
            return;
        }
        let folder = self.repository(agent).folder;
        if folder.is_empty() {
            self.boxes.repository = None;
            return;
        }
        let known = self.boxes.repository.take();
        let mut known = known
            .filter(|known| known.folder == folder)
            .unwrap_or_else(|| {
                let hear = self.hear_repository(&folder, |known, remote| known.remote = remote, cx);
                Followed {
                    remote: None,
                    forge: None,
                    _remote: self.daemon.follow_remote(&folder, hear, cx),
                    follows_forge: None,
                    folder,
                }
            });
        let own = self.boxes.of(agent);
        if !own.is_some_and(|own| own.read(cx).wants_forge(cx)) {
            known.follows_forge = None;
        } else if known.follows_forge.is_none() {
            let hear = self.hear_repository(&known.folder, |known, forge| known.forge = forge, cx);
            known.follows_forge = Some(self.daemon.follow_forge(&known.folder, hear, cx));
        }
        self.boxes.repository = Some(known);
    }

    /// Lets `take` keep what comes for this folder, and shows it in the box.
    fn hear_repository(
        &self,
        folder: &str,
        take: fn(&mut Followed, Option<String>),
        cx: &Context<Self>,
    ) -> Hear<Option<String>> {
        let (screens, window, folder) = (cx.weak_entity(), self.window, folder.to_owned());
        Box::new(move |told, cx: &mut App| {
            // There may be no window any more.
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| {
                    let known = screens.boxes.repository.as_mut();
                    let Some(known) = known.filter(|known| known.folder == folder) else {
                        return;
                    };
                    take(known, told);
                    if let Some(agent) = screens.shown_agent() {
                        screens.refresh_box(&agent, window, cx);
                    }
                })
            });
        })
    }

    pub(crate) fn search_references(
        &self,
        agent: &str,
        text: &str,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let folder = self.repository(agent).folder;
        let answer = self.daemon.search_references(&folder, text);
        let text = text.to_owned();
        self.answer(agent, answer, window, cx, move |own, result, _, _, cx| {
            own.found_references(&text, result.ok(), cx);
        });
    }
}
