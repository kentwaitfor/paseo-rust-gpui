//! The setups of worktrees over the connection.

use gpui::{App, Task};
use paseo_network::Event;
use paseo_protocol::{
    SessionOutboundMessage, WorkspaceSetupRunRequest, WorkspaceSetupSubscribeRequest,
};
use paseo_screens::{Answer, FromSetup, Hear, PreparesWorktrees, Started};
use paseo_workspaces::worktree_setup::WorktreeSetup;

use crate::daemon::{Shared, why};
use crate::project_config;

impl PreparesWorktrees for Shared {
    fn observe_setup(&self, workspace: &str, mut hear: Hear<FromSetup>, cx: &mut App) -> Task<()> {
        let mut setup = self.client.subscribe(WorkspaceSetupSubscribeRequest {
            r#type: Default::default(),
            workspace_id: workspace.into(),
            request_id: String::new(),
        });
        cx.spawn(async move |cx| {
            while let Some(event) = setup.next().await {
                let told = match event {
                    Ok(Event::Snapshot(answer)) => {
                        Ok(answer.payload.snapshot.as_ref().map(WorktreeSetup::from))
                    }
                    Ok(Event::Update(message)) => match &*message {
                        SessionOutboundMessage::WorkspaceSetupProgress(progress) => {
                            Ok(Some(WorktreeSetup::from(&progress.payload)))
                        }
                        _ => continue,
                    },
                    Ok(Event::Bytes(_)) => continue,
                    Err(failure) => Err(why(failure)),
                };
                cx.update(|cx| hear(told, cx));
            }
        })
    }

    fn has_setup(&self, folder: &str) -> Answer<Option<bool>> {
        let (client, folder) = (self.client.clone(), folder.to_owned());
        Box::pin(async move { project_config::has_setup(&client, folder).await })
    }

    fn run_setup(&self, workspace: &str) -> Started {
        let client = self.client.clone();
        let asked = WorkspaceSetupRunRequest {
            r#type: Default::default(),
            workspace_id: workspace.into(),
            request_id: String::new(),
        };
        Box::pin(async move {
            let answer = client.ask(asked).await.map_err(why)?;
            match &answer.payload.error {
                Some(why) if !why.is_empty() => Err(why.clone()),
                _ => Ok(()),
            }
        })
    }
}
