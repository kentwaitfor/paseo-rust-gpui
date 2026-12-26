//! The folders of a workspace, for an app.

use std::collections::BTreeSet;
use std::sync::Arc;

use paseo_client::Failure;
use paseo_client::files::folders::{self, Change, Folders, Found, Listed, NotChanged, ROOT};
use paseo_protocol::DirectorySuggestionsResponsePayloadEntriesItemKind as Kind;
use tokio::sync::watch;

use crate::client::Client;

/// What is known of the folders of a workspace. Copies know the same. Nothing is asked for before
/// somebody lists a folder.
#[derive(Clone)]
pub struct WorkspaceFolders {
    workspace: Arc<str>,
    client: Client,
    known: Arc<watch::Sender<Folders>>,
    shown: watch::Receiver<Folders>,
}

impl Client {
    pub fn folders(&self, workspace: &str) -> WorkspaceFolders {
        let (known, shown) = watch::channel(Folders::default());
        WorkspaceFolders {
            workspace: workspace.trim().into(),
            client: self.clone(),
            known: Arc::new(known),
            shown,
        }
    }
}

impl WorkspaceFolders {
    pub fn shown(&self) -> Folders {
        self.shown.borrow().clone()
    }

    /// Waits until there is something else to see.
    pub async fn changed(&mut self) -> Folders {
        // This has the sender too, so it can't be gone.
        let _ = self.shown.changed().await;
        self.shown.borrow_and_update().clone()
    }

    /// Asks the daemon what is in a folder now.
    pub async fn list(&self, path: &str) -> Listed {
        let path = if path.is_empty() { ROOT } else { path };
        let mut round = None;
        self.known
            .send_modify(|folders| round = Some(folders.asked(path)));
        let answer = match &*self.workspace {
            "" => Err(Failure::NotAsked("Workspace is unavailable".into())),
            workspace => self.client.list_folder(workspace, path).await,
        };
        let mut listed = Listed::Outdated;
        self.known.send_if_modified(|folders| {
            if let Some(round) = round {
                listed = folders.answered(round, answer);
            }
            listed != Listed::Outdated
        });
        listed
    }

    /// Forgets the folders that nobody has open. Whoever refreshes lists the others again.
    pub fn forget_all_but(&self, paths: impl IntoIterator<Item = String>) {
        let paths: BTreeSet<_> = paths.into_iter().collect();
        self.known
            .send_modify(|folders| folders.forget_all_but(&paths));
    }

    /// Files and folders of the whole workspace that fit a text, best first.
    pub async fn search(&self, text: &str, at_most: u32) -> Result<Vec<Found>, Failure> {
        let question = folders::search(&self.workspace, text, at_most);
        folders::found(&self.client.ask(question).await?.payload)
    }

    /// A file whose path ends with a text, such as one that somebody named.
    pub async fn search_ending(&self, ending: &str) -> Result<Option<String>, Failure> {
        let question = folders::search_ending(&self.workspace, ending);
        let found = folders::found(&self.client.ask(question).await?.payload)?;
        let mut files = found.into_iter().filter(|found| found.kind == Kind::File);
        Ok(files.next().map(|file| file.path))
    }

    /// Changes a file or a folder, and lists the folder that it is in again. Says where it is now.
    pub async fn change(&self, change: &Change) -> Result<String, NotChanged> {
        if self.workspace.is_empty() {
            return Err(NotChanged::Refused(None));
        }
        let question = change.question(&self.workspace);
        let answer = self.client.ask_any(question).await?;
        let path = change.outcome(&answer)?;
        self.list(change.folder()).await;
        Ok(path)
    }
}
