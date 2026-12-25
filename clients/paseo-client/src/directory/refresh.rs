//! Collects the pages of a new directory, and what changes meanwhile.

use paseo_protocol::{
    AgentUpdateMessagePayload, FetchAgentsResponseMessagePayload,
    FetchAgentsResponseMessagePayloadEntriesItem, FetchWorkspacesResponseMessagePayload,
    ProjectListResponseMessagePayload, ProjectListResponseMessagePayloadSync,
    ProjectListResponseMessagePayloadSyncMode, SessionOutboundMessage,
};

use super::Places;
use super::agents::Agents;
use super::place::{Place, advance};
use super::workspaces::{Change, Workspaces, project_of};

fn has_only_changes(sync: Option<&ProjectListResponseMessagePayloadSync>) -> bool {
    sync.is_some_and(|sync| sync.mode == ProjectListResponseMessagePayloadSyncMode::Changes)
}

#[derive(Debug, Default)]
pub struct AgentsRefresh {
    entries: Vec<FetchAgentsResponseMessagePayloadEntriesItem>,
    has_only_changes: bool,
    gone: Vec<String>,
    place: Option<Place>,
    pub held: Vec<AgentUpdateMessagePayload>,
}

impl AgentsRefresh {
    pub fn page(&mut self, page: &FetchAgentsResponseMessagePayload) {
        self.entries.extend(page.entries.iter().cloned());
        if let Some(sync) = &page.sync {
            self.has_only_changes = has_only_changes(Some(sync));
            self.gone
                .extend(sync.removals.iter().map(|gone| gone.id.clone()));
            self.place = Some(Place::of_answer(sync));
        }
    }

    /// The agents that it has news of, besides those that there are.
    pub fn named(&self) -> Vec<String> {
        let gone = self.gone.iter().filter(|_| self.has_only_changes);
        let held = self.held.iter().map(|update| match update {
            AgentUpdateMessagePayload::Remove(gone) => &gone.agent_id,
            AgentUpdateMessagePayload::Upsert(update) => &update.agent.id,
        });
        gone.chain(held).cloned().collect()
    }

    pub fn finish(self, agents: &mut Agents, place: &mut Option<Place>) {
        let before = agents.clone();
        if !self.has_only_changes {
            agents.clear();
        }
        for entry in &self.entries {
            agents.put(entry);
        }
        if self.has_only_changes {
            for id in &self.gone {
                agents.remove(id);
            }
        }
        advance(place, self.place);
        for update in self.held {
            advance(place, Place::of_agent(&update));
            agents.apply_to_page(update);
        }
        agents.follow_turns_of(&before);
    }
}

pub struct WorkspacesRefresh {
    /// Starts as what was known, for the changes to add to.
    next: Workspaces,
    projects_place: Option<Place>,
    workspaces_place: Option<Place>,
    /// Set for daemons that do not list projects.
    projects_from_workspaces: bool,
    has_projects: bool,
    has_page: bool,
    /// The first page, if it came before the projects. It can add projects to theirs.
    early: Option<SessionOutboundMessage>,
    pub held: Vec<Change>,
}

impl WorkspacesRefresh {
    pub fn new(known: &Workspaces, projects_from_workspaces: bool) -> Self {
        Self {
            next: known.clone(),
            projects_place: None,
            workspaces_place: None,
            projects_from_workspaces,
            has_projects: projects_from_workspaces,
            has_page: false,
            early: None,
            held: vec![],
        }
    }

    /// Gives back the page that waited for it.
    pub fn projects(
        &mut self,
        answer: &ProjectListResponseMessagePayload,
    ) -> Option<SessionOutboundMessage> {
        if !has_only_changes(answer.sync.as_ref()) {
            self.next.projects = Default::default();
        }
        for project in &answer.projects {
            self.next.put_project(project.clone());
        }
        if let Some(sync) = &answer.sync {
            self.next.remove_projects(sync);
            self.projects_place = Some(Place::of_answer(sync));
        }
        self.has_projects = true;
        self.early.take()
    }

    /// Whether it could take the page already.
    pub fn page(
        &mut self,
        message: &SessionOutboundMessage,
        page: &FetchWorkspacesResponseMessagePayload,
    ) -> bool {
        if !self.has_projects {
            self.early = Some(message.clone());
            return false;
        }
        if !std::mem::replace(&mut self.has_page, true) && !has_only_changes(page.sync.as_ref()) {
            self.next.workspaces = Default::default();
        }
        for workspace in &page.entries {
            self.next.put(workspace.clone());
        }
        if let Some(sync) = &page.sync {
            self.next.remove_workspaces(sync);
            self.workspaces_place = Some(Place::of_answer(sync));
        }
        for project in page.empty_projects.iter().flatten() {
            self.next.put_project(project.clone());
        }
        true
    }

    pub fn finish(mut self, workspaces: &mut Workspaces, places: &mut Places) {
        if self.projects_from_workspaces {
            let told: Vec<_> = self.next.iter().filter_map(project_of).collect();
            for project in told {
                if self.next.project(&project.project_id).is_none() {
                    self.next.put_project(project);
                }
            }
        }
        workspaces.replace(self.next);
        advance(&mut places.projects, self.projects_place);
        advance(&mut places.workspaces, self.workspaces_place);
        for change in self.held {
            places.follow(&change);
            workspaces.apply(change);
        }
    }
}
