//! What the archive wants to know, as the protocol has it.

use std::rc::Rc;

use paseo_archive::{
    Agent, AgentPage, AgentQuery, ArchivedAgent, Before, History, Latest, LatestWorkspace,
    PastAgent, Place, Workspace, WorkspacePage, WorkspaceQuery,
};
use paseo_client::Failure;
use paseo_client::chat::Time;
use paseo_client::synced::{AgentArchive, Collection, WorkspaceArchive};
use paseo_protocol::{
    ArchivedWorkspaceHeadItemAgentsItem, ArchivedWorkspacePayload, FetchAgentHistoryRequestMessage,
    FetchAgentHistoryRequestMessagePage, FetchAgentHistoryRequestMessageSortItem,
    FetchAgentHistoryRequestMessageSortItemDirection as Direction,
    FetchAgentHistoryRequestMessageSortItemKey as SortKey, FetchAgentHistoryResponseMessage,
    FetchAgentsRequestMessageFilter, FetchAgentsResponseMessagePayloadEntriesItem as Entry,
    ProjectCheckoutLitePayload as Checkout, WorkspaceArchiveListRequest,
    WorkspaceArchiveListRequestBefore, WorkspaceArchiveListResponse,
};
use paseo_workspaces::HostId;

/// As many as a host gives of its history.
const HISTORY: i64 = 200;

pub(crate) fn workspaces(query: &WorkspaceQuery<HostId>) -> WorkspaceArchiveListRequest {
    let before = query.before.as_ref();
    WorkspaceArchiveListRequest {
        r#type: Default::default(),
        request_id: String::new(),
        limit: count(query.limit),
        query: query.typed.clone(),
        workspace_id: None,
        include_background: Some(query.with_background),
        before: before.map(|before| WorkspaceArchiveListRequestBefore {
            archived_at: before.archived_at.clone(),
            workspace_id: before.workspace.clone(),
        }),
    }
}

pub(crate) fn agents(query: &AgentQuery<HostId>) -> FetchAgentHistoryRequestMessage {
    FetchAgentHistoryRequestMessage {
        r#type: Default::default(),
        request_id: String::new(),
        filter: Some(FetchAgentsRequestMessageFilter {
            query: None,
            workspace_id: Some(query.place.workspace.clone()),
            cwd: None,
            labels: None,
            project_keys: None,
            statuses: None,
            include_archived: None,
            archived_only: Some(true),
            exclude_subagents: Some(true),
            requires_attention: None,
            thinking_option_id: None,
            include_internal: None,
            include_background: query.with_background.then_some(true),
        }),
        search: query.typed.clone(),
        sort: latest_by(SortKey::ArchivedAt),
        page: Some(FetchAgentHistoryRequestMessagePage {
            limit: count(query.limit),
            cursor: query.after.clone(),
        }),
    }
}

pub(crate) fn history(typed: String) -> FetchAgentHistoryRequestMessage {
    FetchAgentHistoryRequestMessage {
        r#type: Default::default(),
        request_id: String::new(),
        filter: None,
        search: Some(typed),
        sort: latest_by(SortKey::UpdatedAt),
        page: Some(FetchAgentHistoryRequestMessagePage {
            limit: HISTORY,
            cursor: None,
        }),
    }
}

fn latest_by(key: SortKey) -> Option<Vec<FetchAgentHistoryRequestMessageSortItem>> {
    let direction = Direction::Desc;
    Some(vec![FetchAgentHistoryRequestMessageSortItem {
        key,
        direction,
    }])
}

pub(crate) fn count(count: usize) -> i64 {
    count.try_into().unwrap_or(i64::MAX)
}

pub(crate) fn workspace_page(
    host: &HostId,
    answer: WorkspaceArchiveListResponse,
) -> WorkspacePage<HostId> {
    let answer = answer.payload;
    let last = answer.workspaces.last().filter(|_| answer.has_more);
    WorkspacePage {
        before: last.map(|last| Before {
            archived_at: last.archived_at.clone(),
            workspace: last.workspace_id.clone(),
        }),
        workspaces: answer
            .workspaces
            .into_iter()
            .map(|said| Rc::new(workspace(host, said)))
            .collect(),
    }
}

pub(crate) fn agent_page(
    place: &Place<HostId>,
    answer: FetchAgentHistoryResponseMessage,
) -> AgentPage<HostId> {
    let answer = answer.payload;
    let page = answer.page_info;
    let agents = answer.entries.into_iter().map(|Entry { agent, .. }| {
        let archived_at = agent.archived_at.flatten().unwrap_or(agent.updated_at);
        Rc::new(ArchivedAgent {
            place: place.clone(),
            id: agent.id,
            title: agent.title,
            provider: agent.provider,
            archived_at: time(&archived_at),
        })
    });
    AgentPage {
        agents: agents.collect(),
        after: page.next_cursor.filter(|_| page.has_more),
    }
}

pub(crate) fn past(host: &HostId, answer: FetchAgentHistoryResponseMessage) -> History<HostId> {
    let agents = answer.payload.entries.into_iter();
    History {
        host: host.clone(),
        agents: agents.map(past_agent).collect(),
    }
}

fn past_agent(Entry { agent, project, .. }: Entry) -> PastAgent {
    let archived_at = agent.archived_at.flatten().filter(|time| !time.is_empty());
    let mut past = PastAgent {
        id: agent.id,
        title: agent.title,
        provider: agent.provider,
        workspace: agent.workspace_id,
        workspace_name: None,
        project: None,
        project_id: None,
        branch: None,
        folder: agent.cwd,
        last_active_at: time(&agent.updated_at),
        archived_at: archived_at.map(|at| time(&at)),
    };
    if let Some(project) = project {
        past.workspace_name = project.workspace_name.flatten();
        past.project = Some(project.project_name);
        past.project_id = Some(project.project_key);
        past.branch = match project.checkout {
            // Without Git.
            Checkout::Option(_) => None,
            Checkout::Option_(checkout) => checkout.current_branch,
            Checkout::Option__(checkout) => checkout.current_branch,
        };
    }
    past
}

/// What a host archived last, for [`Host`](crate::Host). Make it only when that changes.
pub fn latest_workspaces(
    host: &HostId,
    told: &Collection<WorkspaceArchive>,
) -> Rc<Latest<LatestWorkspace<HostId>>> {
    let rows = told.items().iter().map(|said| LatestWorkspace {
        background: said.background,
        before: Before {
            archived_at: said.archived_at.clone(),
            workspace: said.workspace_id.clone(),
        },
        workspace: Rc::new(workspace(
            host,
            ArchivedWorkspacePayload {
                workspace_id: said.workspace_id.clone(),
                project_id: said.project_id.clone(),
                project_name: said.project_name.clone(),
                name: said.name.clone(),
                branch: said.branch.clone(),
                archived_at: said.archived_at.clone(),
                agents: said.agents.clone(),
            },
        )),
    });
    Rc::new(Latest {
        rows: rows.collect(),
        is_all: told.about().complete,
    })
}

/// The agents that were archived last in a workspace.
pub fn latest_agents(
    place: &Place<HostId>,
    told: &Collection<AgentArchive>,
) -> Rc<Latest<Rc<ArchivedAgent<HostId>>>> {
    let rows = told.items().iter().map(|said| {
        Rc::new(ArchivedAgent {
            place: place.clone(),
            id: said.id.clone(),
            title: said.title.clone(),
            provider: said.provider.clone(),
            archived_at: time(&said.archived_at),
        })
    });
    Rc::new(Latest {
        rows: rows.collect(),
        is_all: told.about().complete,
    })
}

fn workspace(host: &HostId, said: ArchivedWorkspacePayload) -> Workspace<HostId> {
    Workspace {
        place: Place {
            host: host.clone(),
            workspace: said.workspace_id,
        },
        name: said.name,
        project: said.project_name,
        project_id: said.project_id,
        branch: said.branch,
        archived_at: time(&said.archived_at),
        agents: said.agents.into_iter().map(agent).collect(),
    }
}

fn agent(said: ArchivedWorkspaceHeadItemAgentsItem) -> Rc<Agent> {
    Rc::new(Agent {
        id: said.id,
        title: said.title,
        provider: said.provider,
    })
}

/// In milliseconds since 1970. Daemons write it well.
pub(crate) fn time(text: &str) -> i64 {
    Time::parse(text).unwrap_or_default().0
}

/// Without the name of what was asked for.
pub(crate) fn own_words(failure: &Failure) -> String {
    match failure {
        Failure::Refused { error, .. } => error.clone(),
        _ => failure.to_string(),
    }
}
