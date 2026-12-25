//! What one commit changed, in a tab.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{Context, Entity, Subscription, Task, Window};
use paseo_changes::{File, file_without_text};
use paseo_changes_view::{CommitPanel, CommitTold, Preferred};
use paseo_protocol::CheckoutCommitsListResponsePayloadCommitsItem as About;
use paseo_ui::content::Choices;
use paseo_ui::storage::storage;
use paseo_ui::theme::ActiveTheme;

use crate::changes::{read_preferences, write_preferences};
use crate::repository::Repository;

pub(crate) struct CommitPane {
    sha: String,
    repository: Entity<Repository>,
    panel: Entity<CommitPanel>,
    texts: BTreeMap<String, Text>,
    is_seen: bool,
    _hearing: [Subscription; 2],
}

/// What is known of a file in the commit.
enum Text {
    Asked(#[expect(dead_code, reason = "it ends when this goes")] Task<()>),
    /// It stays the same for good.
    Known(Arc<File>),
    /// The daemon has none. That can change.
    None,
    Failed,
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
            sha: sha.to_owned(),
            _hearing: [
                cx.observe(&repository, |pane, _, cx| pane.show(cx)),
                cx.subscribe(&panel, |_, _, Preferred(preferences), cx| {
                    write_preferences(&*storage(cx), *preferences);
                }),
            ],
            repository,
            panel,
            texts: BTreeMap::new(),
            is_seen: false,
        }
    }

    pub(crate) fn follow(&mut self, is_seen: bool, cx: &mut Context<Self>) {
        let comes_back = is_seen && !self.is_seen;
        self.is_seen = is_seen;
        if comes_back {
            // Another try, for what may be different by now.
            self.texts
                .retain(|_, text| matches!(text, Text::Asked(_) | Text::Known(_)));
        }
        if is_seen {
            // Another tab may have changed them.
            let preferences = read_preferences(&*storage(cx));
            self.panel
                .update(cx, |panel, cx| panel.set_preferences(preferences, cx));
            self.show(cx);
        }
    }

    fn about(&self, cx: &Context<Self>) -> Option<About> {
        let commits = self.repository.read(cx).commits().value.clone()?;
        let mut commits = commits.commits.iter().map(|commit| &commit.about);
        commits.find(|about| about.sha == self.sha).cloned()
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        let about = self.about(cx);
        let repository = self.repository.read(cx);
        let is_known = repository.commits().value.is_some();
        let told = if !repository.can().list_commits {
            CommitTold::Unsupported
        } else if !is_known && repository.commits().failure.is_some() {
            CommitTold::Failed
        } else if !is_known {
            CommitTold::Loading
        } else {
            self.ask(about.as_ref(), cx);
            self.files(about.as_ref())
        };
        self.panel.update(cx, |panel, cx| panel.tell(told, cx));
    }

    /// Gets every file that is not here yet.
    fn ask(&mut self, about: Option<&About>, cx: &mut Context<Self>) {
        if !self.is_seen || !self.repository.read(cx).is_connected() {
            return;
        }
        for file in about.iter().flat_map(|about| &about.files) {
            if self.texts.contains_key(&file.path) {
                continue;
            }
            let path = file.path.clone();
            let asked = self
                .repository
                .update(cx, |own, cx| own.file_in_commit(&self.sha, &path, cx));
            let task = cx.spawn(async move |pane, cx| {
                let text = match asked.await {
                    Ok(Some(file)) => Text::Known(Arc::new(file)),
                    Ok(None) => Text::None,
                    Err(_) => Text::Failed,
                };
                // Its tab may be closed by now.
                let _ = pane.update(cx, |pane, cx| {
                    pane.texts.insert(path, text);
                    pane.show(cx);
                });
            });
            self.texts.insert(file.path.clone(), Text::Asked(task));
        }
    }

    /// In the order of the commit, and without those that are still on their way.
    fn files(&self, about: Option<&About>) -> CommitTold {
        if self.texts.values().any(|text| matches!(text, Text::Failed)) {
            return CommitTold::Failed;
        }
        let all = about
            .map(|about| about.files.as_slice())
            .unwrap_or_default();
        let files: Vec<_> = all
            .iter()
            .filter_map(|file| match self.texts.get(&file.path)? {
                Text::Known(file) => Some(file.clone()),
                Text::None => Some(Arc::new(file_without_text(file))),
                Text::Asked(_) | Text::Failed => None,
            })
            .collect();
        match files.is_empty() && !all.is_empty() {
            true => CommitTold::Loading,
            false => CommitTold::Files(files),
        }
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
