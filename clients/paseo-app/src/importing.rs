//! Importing a session over the connection.

use paseo_client::chat::Time;
use paseo_client::sessions::{Import, Wanted};
use paseo_screens::{Answer, Imported, ImportsSessions};
use paseo_workspaces::importing::{Found, Question, Session, SessionKey, Wish};

use crate::daemon::Shared;

impl ImportsSessions for Shared {
    fn list_sessions(&self, question: &Question) -> Answer<Found> {
        let client = self.client.clone();
        let wanted = Wanted {
            provider: question.provider.clone(),
            folder: question.folder.clone(),
            text: question.text.clone(),
            limit: question.limit,
        };
        Box::pin(async move {
            let said = client.recent_sessions(&wanted).await?;
            let mut problems = said.provider_errors.unwrap_or_default().into_iter();
            let sessions = said.entries.into_iter().map(|entry| Session {
                key: SessionKey {
                    provider: entry.provider_id,
                    handle: entry.provider_handle_id,
                },
                folder: entry.cwd,
                title: entry.title,
                first_prompt: entry.first_prompt_preview,
                last_prompt: entry.last_prompt_preview,
                last_activity: Time::parse(&entry.last_activity_at).unwrap_or_default(),
            });
            let already_imported = said.filtered_already_imported_count.unwrap_or_default();
            Ok(Found {
                sessions: sessions.collect(),
                already_imported: already_imported.try_into().unwrap_or_default(),
                problem: problems
                    .find(|problem| problem.provider == wanted.provider)
                    .map(|problem| problem.message),
            })
        })
    }

    fn import_session(&self, wish: &Wish) -> Answer<Imported> {
        let client = self.client.clone();
        let import = Import {
            provider: wish.session.provider.clone(),
            handle: wish.session.handle.clone(),
            folder: wish.folder.clone(),
            workspace: wish.workspace.clone(),
        };
        Box::pin(async move {
            let agent = client.import_session(&import).await?;
            Ok(Imported {
                agent: agent.id,
                folder: agent.cwd,
                workspace: agent.workspace_id,
            })
        })
    }

    fn follow_session_providers(&self, folder: Option<Option<&str>>) {
        self.0.follow_importable(folder);
    }
}
