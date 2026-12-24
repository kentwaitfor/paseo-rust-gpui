//! Clients from before version 0.22 expect a project on every workspace and agent. They get what
//! they always got: nothing about those without one.

use paseo_protocol::{
    AgentUpdateMessagePayload, AgentUpdateMessagePayloadRemove, AgentUpdateMessagePayloadUpsert,
    CreationSnapshot, CreationSnapshotWorkspace, FetchAgentsResponseMessagePayloadEntriesItem,
    SessionOutboundMessage as Answer, WorkspaceUpdateMessagePayload,
    WorkspaceUpdateMessagePayloadRemove, WorkspaceUpdateMessagePayloadUpsert,
};

const NEEDS_NEWER: &str = "Projectless workspaces require a newer client";

/// Takes everything without a project out of a message.
pub fn leave_out(message: &mut Answer) {
    match message {
        Answer::FetchWorkspacesResponse(answer) => answer.payload.entries.retain(has_project),
        Answer::FetchWorkspaceResponse(answer) => {
            hide(&mut answer.payload.workspace);
        }
        Answer::OpenProjectResponse(answer) => {
            let answer = &mut answer.payload;
            if hide(&mut answer.workspace) {
                answer.error.get_or_insert_with(|| NEEDS_NEWER.into());
            }
        }
        Answer::WorkspaceArchiveListResponse(answer) => {
            let known = &mut answer.payload.workspaces;
            known.retain(|one| one.project_id.is_some());
        }
        Answer::FetchAgentsResponse(answer) => answer.payload.entries.retain(is_placed),
        Answer::FetchAgentHistoryResponse(answer) => answer.payload.entries.retain(is_placed),
        Answer::WorkspaceCreateResponse(answer) => {
            let answer = &mut answer.payload;
            let hidden = hide(&mut answer.workspace);
            if answer.creation.as_mut().is_some_and(hide_creation) || hidden {
                answer.agent = None;
            }
            if hidden && answer.error.as_ref().is_none_or(String::is_empty) {
                answer.error = Some(NEEDS_NEWER.into());
            }
        }
        Answer::WorkspaceCreateUpdate(update) => {
            let update = &mut update.payload;
            if hide(&mut update.workspace) {
                update.agent = None;
            }
        }
        Answer::AgentCreateUpdate(update) => {
            let update = &mut update.payload;
            if hide(&mut update.workspace) {
                update.agent = None;
            }
        }
        Answer::AgentCreateResponse(answer) => {
            answer.payload.creation.as_mut().map(hide_creation);
        }
        Answer::CreationSubscribeResponse(answer) => {
            answer.payload.snapshot.as_mut().map(hide_creation);
        }
        Answer::WorkspaceUpdate(update) => {
            if let WorkspaceUpdateMessagePayload::Upsert(new) = &update.payload
                && !has_project(&new.workspace)
            {
                update.payload = WorkspaceUpdateMessagePayload::Remove(Box::new(gone(new)));
            }
        }
        Answer::AgentUpdate(update) => {
            if let AgentUpdateMessagePayload::Upsert(new) = &update.payload
                && new.project == Some(None)
            {
                update.payload = AgentUpdateMessagePayload::Remove(Box::new(agent_gone(new)));
            }
        }
        _ => {}
    }
}

fn has_project(workspace: &CreationSnapshotWorkspace) -> bool {
    workspace.project_id.is_some()
}

fn is_placed(entry: &FetchAgentsResponseMessagePayloadEntriesItem) -> bool {
    entry.project.is_some()
}

/// Returns whether there was something to hide.
fn hide(workspace: &mut Option<CreationSnapshotWorkspace>) -> bool {
    workspace.take_if(|one| !has_project(one)).is_some()
}

fn hide_creation(creation: &mut CreationSnapshot) -> bool {
    let hidden = hide(&mut creation.workspace);
    if hidden {
        creation.agent = None;
    }
    hidden
}

fn gone(new: &WorkspaceUpdateMessagePayloadUpsert) -> WorkspaceUpdateMessagePayloadRemove {
    WorkspaceUpdateMessagePayloadRemove {
        kind: Default::default(),
        id: new.workspace.id.clone(),
        subscription_id: new.subscription_id.clone(),
        generation: new.generation.clone(),
        seq: new.seq,
        empty_project: None,
        removed_project_id: None,
    }
}

fn agent_gone(new: &AgentUpdateMessagePayloadUpsert) -> AgentUpdateMessagePayloadRemove {
    AgentUpdateMessagePayloadRemove {
        kind: Default::default(),
        agent_id: new.agent.id.clone(),
        subscription_id: new.subscription_id.clone(),
        generation: new.generation.clone(),
        seq: new.seq,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn left(message: Value) -> Value {
        let mut message = serde_json::from_value(message).unwrap();
        leave_out(&mut message);
        serde_json::to_value(message).unwrap()
    }

    fn workspace(id: &str, project: Option<&str>) -> Value {
        json!({
            "id": id, "projectId": project, "projectDisplayName": project,
            "projectRootPath": project, "projectKind": project.map(|_| "git"),
            "workspaceKind": "directory", "name": id, "status": "done", "activityAt": null,
            "scripts": [],
        })
    }

    #[test]
    fn old_clients_see_only_workspaces_with_a_project() {
        let entries = [workspace("a", Some("p")), workspace("b", None)];
        let listed = left(json!({
            "type": "fetch_workspaces_response",
            "payload": {
                "requestId": "r", "entries": entries,
                "pageInfo": { "nextCursor": null, "prevCursor": null, "hasMore": false },
            },
        }));
        let listed = listed["payload"]["entries"].as_array().unwrap();
        assert_eq!((listed.len(), &listed[0]["id"]), (1, &json!("a")));

        let made = left(json!({
            "type": "workspace.create.response",
            "payload": {
                "requestId": "r", "workspace": workspace("b", None), "setupTerminalId": null,
                "error": null,
            },
        }));
        assert_eq!(made["payload"]["workspace"], Value::Null);
        assert_eq!(made["payload"]["error"], NEEDS_NEWER);
    }

    #[test]
    fn news_of_a_workspace_without_a_project_says_that_it_is_gone() {
        let update = |project| {
            left(json!({
                "type": "workspace_update",
                "payload": {
                    "kind": "upsert", "workspace": workspace("b", project), "generation": "g",
                    "seq": 3,
                },
            }))
        };
        let gone = json!({ "kind": "remove", "id": "b", "generation": "g", "seq": 3 });
        assert_eq!(update(None)["payload"], gone);
        assert_eq!(update(Some("p"))["payload"]["kind"], "upsert");
    }
}
