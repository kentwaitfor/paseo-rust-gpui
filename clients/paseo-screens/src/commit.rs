//! What one commit changed, in a tab.

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{Context, Entity, Subscription, Task, Window};
use paseo_changes::{CommitFiles, OpenCommit};
use paseo_changes_view::{CommitPanel, CommitSays, Preferred};
use paseo_ui::content::Choices;
use paseo_ui::storage::storage;
use paseo_ui::theme::ActiveTheme;

use crate::changes::{read_preferences, write_preferences};
use crate::repository::Repository;

pub(crate) struct CommitPane {
    commit: OpenCommit,
    repository: Entity<Repository>,
    panel: Entity<CommitPanel>,
    /// The questions that are on their way, by the path of their file. They end when this goes.
    asked: BTreeMap<String, Task<()>>,
    is_seen: bool,
    is_connected: bool,
    _hearing: [Subscription; 2],
}

impl CommitPane {
    pub(crate) fn new(
        sha: &str,
        repository: Entity<Repository>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let look = Choices::of(cx);
        let panel = cx.new(|cx| CommitPanel::new(look, window, cx));
        Self {
            commit: OpenCommit::new(sha),
            _hearing: [
                cx.observe(&repository, |pane, _, cx| {
                    let was_connected = pane.is_connected;
                    pane.show(!was_connected, cx);
                }),
                cx.subscribe(&panel, |_, _, Preferred(preferences), cx| {
                    write_preferences(&*storage(cx), *preferences);
                }),
            ],
            repository,
            panel,
            asked: BTreeMap::new(),
            is_seen: false,
            is_connected: false,
        }
    }

    pub(crate) fn follow(&mut self, is_seen: bool, cx: &mut Context<Self>) {
        let comes_back = is_seen && !self.is_seen;
        self.is_seen = is_seen;
        if is_seen {
            // Another tab may have changed them.
            let preferences = read_preferences(&*storage(cx));
            self.panel
                .update(cx, |panel, cx| panel.set_preferences(preferences, cx));
            self.show(comes_back, cx);
        }
    }

    /// `is_anew` is for another try, because what did not work may work by now.
    fn show(&mut self, is_anew: bool, cx: &mut Context<Self>) {
        let repository = self.repository.read(cx);
        self.is_connected = repository.is_connected();
        self.commit.tell_list(match repository.can().list_commits {
            true => CommitFiles::of(self.commit.sha(), repository.commits()),
            false => CommitFiles::Unsupported,
        });
        if self.is_seen && self.is_connected {
            let wanted = match is_anew {
                true => self.commit.ask_again(),
                false => self.commit.ask(),
            };
            for path in wanted {
                self.ask(path, cx);
            }
        }
        self.say(cx);
    }

    fn ask(&mut self, path: String, cx: &mut Context<Self>) {
        let asked = self.repository.update(cx, |own, cx| {
            own.file_in_commit(self.commit.sha(), &path, cx)
        });
        let about = path.clone();
        let task = cx.spawn(async move |pane, cx| {
            let answer = asked.await;
            // Its tab may be closed by now.
            let _ = pane.update(cx, |pane, cx| {
                pane.commit.tell_file(&about, answer);
                pane.say(cx);
            });
        });
        self.asked.insert(path, task);
    }

    fn say(&self, cx: &mut Context<Self>) {
        let says = CommitSays::Commit(self.commit.shown());
        self.panel.update(cx, |panel, cx| panel.tell(says, cx));
    }
}

impl Render for CommitPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
            .size_full()
            .text_color(cx.theme().colors.foreground)
            .child(self.panel.clone())
    }
}
