//! Answers to requests about the labels of workspaces.

use paseo_core::workspaces::labels::{Color, Label};
use paseo_protocol::{
    SessionOutboundMessage as Answer, WorkspaceLabelAssignmentSetRequest,
    WorkspaceLabelAssignmentSetResponse, WorkspaceLabelAssignmentSetResponsePayload,
    WorkspaceLabelColor, WorkspaceLabelDefinition, WorkspaceLabelDeleteInspectRequest,
    WorkspaceLabelDeleteInspectResponse, WorkspaceLabelDeleteInspectResponsePayload,
    WorkspaceLabelDeleteRequest, WorkspaceLabelDeleteResponse, WorkspaceLabelDeleteResponsePayload,
    WorkspaceLabelUpdateRequest, WorkspaceLabelUpdateResponse, WorkspaceLabelUpdateResponsePayload,
};

use super::Daemon;
use crate::workspaces::LabelsError;

macro_rules! colors {
    ($($color:ident)*) => {
        fn color(asked: WorkspaceLabelColor) -> Color {
            match asked {
                $(WorkspaceLabelColor::$color => Color::$color,)*
            }
        }

        pub fn describe(label: Label) -> WorkspaceLabelDefinition {
            let color = match label.color {
                $(Color::$color => WorkspaceLabelColor::$color,)*
            };
            WorkspaceLabelDefinition { name: label.name, color }
        }
    };
}

colors!(Violet Sky Emerald Orange Pink Indigo Teal Red Amber Blue);

fn count(workspaces: usize) -> i64 {
    i64::try_from(workspaces).unwrap_or(i64::MAX)
}

pub async fn set(
    daemon: &Daemon,
    request: WorkspaceLabelAssignmentSetRequest,
) -> Result<Answer, LabelsError> {
    let label = Label {
        color: color(request.label.color),
        name: request.label.name,
    };
    let workspaces = &daemon.workspaces;
    let set = workspaces.set_label(&request.workspace_id, label, request.assigned);
    let (label, workspace_labels) = set.await?;
    let response = WorkspaceLabelAssignmentSetResponse {
        r#type: Default::default(),
        payload: WorkspaceLabelAssignmentSetResponsePayload {
            request_id: request.request_id,
            label: describe(label),
            workspace_labels,
        },
    };
    Ok(Answer::WorkspaceLabelAssignmentSetResponse(Box::new(
        response,
    )))
}

pub async fn edit(
    daemon: &Daemon,
    request: WorkspaceLabelUpdateRequest,
) -> Result<Answer, LabelsError> {
    let color = request.color.map(color);
    let new_name = request.new_name.as_deref();
    let edited = daemon.workspaces.edit_label(&request.name, new_name, color);
    let (label, workspaces) = edited.await?;
    let response = WorkspaceLabelUpdateResponse {
        r#type: Default::default(),
        payload: WorkspaceLabelUpdateResponsePayload {
            request_id: request.request_id,
            label: describe(label),
            affected_workspace_count: count(workspaces),
        },
    };
    Ok(Answer::WorkspaceLabelUpdateResponse(Box::new(response)))
}

pub async fn delete(
    daemon: &Daemon,
    request: WorkspaceLabelDeleteRequest,
) -> Result<Answer, LabelsError> {
    let workspaces = daemon.workspaces.delete_label(&request.name).await?;
    let response = WorkspaceLabelDeleteResponse {
        r#type: Default::default(),
        payload: WorkspaceLabelDeleteResponsePayload {
            request_id: request.request_id,
            affected_workspace_count: count(workspaces),
        },
    };
    Ok(Answer::WorkspaceLabelDeleteResponse(Box::new(response)))
}

pub async fn inspect(
    daemon: &Daemon,
    request: WorkspaceLabelDeleteInspectRequest,
) -> Result<Answer, LabelsError> {
    let workspaces = daemon.workspaces.count_labeled(&request.name).await?;
    let response = WorkspaceLabelDeleteInspectResponse {
        r#type: Default::default(),
        payload: WorkspaceLabelDeleteInspectResponsePayload {
            request_id: request.request_id,
            affected_workspace_count: count(workspaces),
        },
    };
    Ok(Answer::WorkspaceLabelDeleteInspectResponse(Box::new(
        response,
    )))
}
