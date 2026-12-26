//! The tabs of an open workspace: one for each of its agents and terminals, those for the agents
//! that the user is about to start, and those of files that the user opened, of what changed in
//! the workspace, and of commits.
//!
//! The original has more kinds of them, and can put several beside each other.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use paseo_client::chat::Time;
use paseo_client::directory::{Agent, Progress};
use paseo_client::subagents::{self, SubagentKey};
use paseo_client::terminals;
use paseo_protocol::WorkspaceScriptPayload;

use crate::activity::{Agents, counts_for, workspace_of};
use crate::closed::{ClosedTab, Place};
use crate::draft_setup::DraftSetup;
use crate::key::WorkspaceKey;
use crate::state::State;
use crate::subagents::Row;

/// What a tab is about: the daemon's ID of it, the path of a file, or the whole name of a commit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    Agent(String),
    Terminal(String),
    /// What the provider of an agent started by itself.
    Subagent(SubagentKey),
    /// An agent that is not there yet, with the client's own name for it.
    Draft(String),
    /// In the folder of the workspace, or a full path. See [`FileSpot`].
    File(String),
    /// Everything that changed in the workspace.
    Changes,
    Commit(String),
}

/// The file among the changes that the user wanted to see last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedFile {
    pub path: String,
    /// In milliseconds since 1970.
    pub at: i64,
}

/// A file that somebody points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSpot {
    path: String,
    lines: Option<Lines>,
}

/// Some lines of a file, from the first to the last. Their numbers are from one on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lines {
    pub start: u64,
    pub end: Option<u64>,
}

impl FileSpot {
    /// `None` if the path says nothing. An end before the start does not count.
    pub fn new(path: &str, start: Option<u64>, end: Option<u64>) -> Option<Self> {
        let path = path.trim().replace('\\', "/");
        let start = start.filter(|start| *start > 0);
        let lines = start.map(|start| Lines {
            start,
            end: end.filter(|end| *end >= start),
        });
        (!path.is_empty()).then_some(Self { path, lines })
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn lines(&self) -> Option<Lines> {
        self.lines
    }
}

/// What has a tab, from left to right, and which of them is to see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tabs {
    workspace: WorkspaceKey,
    open: Vec<Subject>,
    selected: Option<Subject>,
    /// What was to see last comes first.
    recent: Vec<Subject>,
    /// The agents that the user asked for. They stay until the daemon knows better.
    asked: BTreeSet<String>,
    /// The agents that are about to be archived. They get no tab, although the daemon does not say it
    /// yet.
    leaving: BTreeSet<String>,
    /// What the new agents get that the daemon is starting, by the client's names for them.
    starting: BTreeMap<String, String>,
    /// What new agents start with, by the same names. Most start with what the user chose last.
    setups: BTreeMap<String, DraftSetup>,
    /// The terminals of scripts that have just started, which no list has yet.
    started: BTreeSet<String>,
    /// Where the user went last in the open files.
    lines: BTreeMap<String, Lines>,
    /// Where the user went last in the changes.
    changed: Option<WantedFile>,
}

/// What a tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub subject: Subject,
    /// `None` until it has a name of its own.
    pub title: Option<String>,
    pub state: Option<State>,
    /// Of an agent or a subagent that is known.
    pub provider: Option<String>,
    pub is_selected: bool,
    /// Holds something that the user wrote and that is lost with the tab.
    pub is_unsaved: bool,
    /// Only of an agent.
    pub last_activity: Option<Time>,
}

impl Tabs {
    /// How many tabs stay as they are while another one is to see, with that one.
    const ALIVE: usize = 3;

    pub fn new(workspace: WorkspaceKey) -> Self {
        Self {
            workspace,
            open: Vec::new(),
            selected: None,
            recent: Vec::new(),
            asked: BTreeSet::new(),
            leaving: BTreeSet::new(),
            starting: BTreeMap::new(),
            setups: BTreeMap::new(),
            started: BTreeSet::new(),
            lines: BTreeMap::new(),
            changed: None,
        }
    }

    /// As they were when the app ran last.
    pub(crate) fn kept(
        workspace: WorkspaceKey,
        open: Vec<Subject>,
        selected: Option<Subject>,
        asked: BTreeSet<String>,
        setups: BTreeMap<String, DraftSetup>,
        lines: BTreeMap<String, Lines>,
        changed: Option<WantedFile>,
    ) -> Self {
        Self {
            workspace,
            open,
            recent: selected.iter().cloned().collect(),
            selected,
            asked,
            leaving: BTreeSet::new(),
            starting: BTreeMap::new(),
            setups,
            started: BTreeSet::new(),
            lines,
            changed,
        }
    }

    /// Whether there is no difference that lasts until the next start.
    pub(crate) fn is_kept_as(&self, other: &Self) -> bool {
        (
            &self.open,
            &self.selected,
            &self.asked,
            &self.lines,
            &self.changed,
        ) == (
            &other.open,
            &other.selected,
            &other.asked,
            &other.lines,
            &other.changed,
        )
    }

    /// The agents that the user asked for.
    pub(crate) fn asked(&self) -> impl Iterator<Item = &String> {
        self.asked.iter()
    }

    pub fn workspace(&self) -> &WorkspaceKey {
        &self.workspace
    }

    pub fn selected(&self) -> Option<&Subject> {
        self.selected.as_ref()
    }

    pub fn open(&self) -> &[Subject] {
        &self.open
    }

    /// The agents that have a tab.
    pub fn agents(&self) -> impl Iterator<Item = &String> {
        self.open.iter().filter_map(|open| match open {
            Subject::Agent(id) => Some(id),
            _ => None,
        })
    }

    /// The agents that are not there yet.
    pub fn drafts(&self) -> impl Iterator<Item = &String> {
        self.open.iter().filter_map(|open| match open {
            Subject::Draft(id) => Some(id),
            _ => None,
        })
    }

    /// The tab that is to see and those that were before it. All others start anew when the user
    /// comes back to them.
    pub fn alive(&self) -> &[Subject] {
        &self.recent
    }

    pub fn select(&mut self, subject: &Subject) {
        if self.open.contains(subject) {
            self.show(Some(subject.clone()));
        }
    }

    /// Goes to it. It gets a tab if it has none, whatever is known of it.
    pub fn go_to(&mut self, subject: Subject) {
        if let Subject::Agent(id) = &subject {
            self.asked.insert(id.clone());
            self.leaving.remove(id);
        }
        self.add(subject.clone());
        self.show(Some(subject));
    }

    /// Opens a tab for a new agent that starts with this.
    pub fn go_to_new(&mut self, draft: &str, setup: Option<DraftSetup>) {
        if let Some(setup) = setup {
            self.setups.insert(draft.into(), setup);
        }
        self.go_to(Subject::Draft(draft.into()));
    }

    /// What this new agent starts with, if its tab came from another agent.
    pub fn setup(&self, draft: &str) -> Option<&DraftSetup> {
        self.setups.get(draft)
    }

    /// Goes to the terminal of a script that has just started. Its tab stays although no list has it
    /// yet, until [`Self::forget_started`].
    pub fn go_to_started(&mut self, terminal: String) {
        self.started.insert(terminal.clone());
        self.go_to(Subject::Terminal(terminal));
    }

    /// There is a new list of terminals, which has all that have started before.
    pub fn forget_started(&mut self) {
        self.started.clear();
    }

    /// Goes to a file, which has one tab whatever lines of it the user wants to see.
    pub fn go_to_file(&mut self, file: &FileSpot) {
        self.go_to(Subject::File(file.path.clone()));
        match file.lines {
            Some(lines) => self.lines.insert(file.path.clone(), lines),
            None => self.lines.remove(&file.path),
        };
    }

    /// Goes to a file that the user picked in a list. It takes the place of the file that is to
    /// see, so that a look through many files leaves one tab.
    pub fn look_at_file(&mut self, file: &FileSpot) {
        let subject = Subject::File(file.path.clone());
        if let Some(Subject::File(shown)) = self.selected.clone()
            && !self.open.contains(&subject)
        {
            let shown = Subject::File(shown);
            let places = self.open.iter_mut().chain(&mut self.recent);
            for place in places.filter(|place| **place == shown) {
                *place = subject.clone();
            }
            if let Subject::File(path) = &shown {
                self.lines.remove(path);
            }
            self.selected = Some(subject);
        }
        self.go_to_file(file);
    }

    /// Goes to the changes, and there to a file if somebody picked one.
    pub fn go_to_changes(&mut self, file: Option<WantedFile>) {
        self.go_to(Subject::Changes);
        self.changed = file;
    }

    /// The file that the user picked last to see its changes.
    pub fn changed_file(&self) -> Option<&WantedFile> {
        self.changed.as_ref()
    }

    /// Where the user went last in an open file.
    pub fn lines(&self, path: &str) -> Option<Lines> {
        self.lines.get(path).copied()
    }

    /// The user is done with these.
    pub fn close(&mut self, subjects: &[Subject]) {
        self.close_unless(|subject| !subjects.contains(subject));
    }

    /// The tab of an agent as it is now, for [`Self::reopen`]. `is_archived` says whether the agent is
    /// archived when it closes.
    pub fn closed(&self, id: &str, was: Option<&Agent>, is_archived: bool) -> ClosedTab {
        let own = Subject::Agent(id.into());
        let at = self.open.iter().position(|open| *open == own);
        let at = at.unwrap_or_default();
        ClosedTab {
            agent: id.into(),
            is_archived,
            was: was.cloned().map(Arc::new),
            place: Place {
                at,
                after: (at > 0).then(|| self.open[at - 1].clone()),
            },
        }
    }

    /// Goes to it, where it was before. It stays even if the agent is still archived.
    pub fn reopen(&mut self, tab: &ClosedTab) {
        let own = Subject::Agent(tab.agent.clone());
        if !self.open.contains(&own) {
            let after = self
                .open
                .iter()
                .position(|open| Some(open) == tab.place.after.as_ref());
            let at = after.map_or(tab.place.at, |after| after + 1);
            self.open.insert(at.min(self.open.len()), own.clone());
        }
        self.go_to(own);
    }

    /// This agent is about to be archived. Until the daemon says so, it gets no tab by itself.
    pub fn leave(&mut self, agent: &str) {
        self.leaving.insert(agent.into());
    }

    pub fn is_leaving(&self, agent: &str) -> bool {
        self.leaving.contains(agent)
    }

    /// It was not archived.
    pub fn stays(&mut self, agent: &str) {
        self.leaving.remove(agent);
    }

    /// The daemon starts this agent now, with this prompt.
    pub fn start(&mut self, draft: &str, prompt: &str) {
        self.starting.insert(draft.into(), prompt.trim().into());
    }

    /// The agent did not start, so the user can try again.
    pub fn did_not_start(&mut self, draft: &str) {
        self.starting.remove(draft);
    }

    /// The agent is there, and takes over the tab where the user wrote its first prompt.
    pub fn started(&mut self, draft: &str, agent: &str) {
        self.starting.remove(draft);
        self.setups.remove(draft);
        let (draft, id) = (Subject::Draft(draft.into()), agent.to_owned());
        if self.open.contains(&draft) {
            self.turn_into(&draft, Subject::Agent(id.clone()));
            self.asked.insert(id);
        }
    }

    /// A new agent takes over the tab of this one.
    pub fn start_anew(&mut self, agent: &str, draft: &str, setup: Option<DraftSetup>) {
        self.asked.remove(agent);
        if let Some(setup) = setup {
            self.setups.insert(draft.into(), setup);
        }
        let agent = Subject::Agent(agent.into());
        if self.open.contains(&agent) {
            self.turn_into(&agent, Subject::Draft(draft.into()));
        }
    }

    fn turn_into(&mut self, before: &Subject, after: Subject) {
        // The user may have opened it from elsewhere.
        self.open.retain(|open| *open != after);
        self.recent.retain(|recent| *recent != after);
        let was_selected = self.selected.as_ref() == Some(&after);
        let all = self.open.iter_mut().chain(&mut self.recent);
        for subject in all.chain(&mut self.selected).filter(|own| *own == before) {
            *subject = after.clone();
        }
        if was_selected {
            self.show(Some(after));
        }
    }

    /// Takes over which agents there are. `is_complete` is false while more are to come. An agent
    /// that another one started in the same workspace gets no tab by itself, but keeps the one it
    /// has. While one of the user's own starts, no other gets a tab, because it can be that one.
    pub fn follow<'a>(&mut self, agents: impl Iterator<Item = &'a Agent>, is_complete: bool) {
        let agents: Agents<'_> = agents.map(|agent| (&*agent.said.id, agent)).collect();
        let workspace = self.workspace.id.clone();
        let is_here = |id: &str| {
            let agent = agents.get(id).copied();
            agent.and_then(workspace_of) == Some(&*workspace)
        };
        if is_complete {
            // From now on, these go when they are archived, as all others do.
            self.asked.retain(|id| {
                let place = agents.get(&**id).and_then(|agent| workspace_id(agent));
                place.is_none() || place == Some(&*workspace) && !is_here(id)
            });
            let asked = self.asked.clone();
            self.close_unless(|subject| match subject {
                Subject::Agent(id) => is_here(id) || asked.contains(id),
                // These stay until the user closes them, as in the original.
                _ => true,
            });
        }
        self.leaving.retain(|id| match agents.get(&**id) {
            Some(_) => is_here(id),
            None => !is_complete,
        });
        if !self.starting.is_empty() {
            return;
        }
        let mut news: Vec<_> = agents
            .values()
            .filter(|agent| {
                counts_for(agent, &agents, &self.workspace.host) == Some(&*self.workspace.id)
                    && !self.leaving.contains(&agent.said.id)
            })
            .collect();
        news.sort_by_key(|agent| (Time::parse(&agent.said.created_at), &agent.said.id));
        for agent in news {
            self.add(Subject::Agent(agent.said.id.clone()));
        }
    }

    /// Takes over which terminals there are. Those that run one of the workspace's scripts get no
    /// tab by themselves.
    pub fn follow_terminals(&mut self, list: &terminals::List, scripts: &[WorkspaceScriptPayload]) {
        if list.progress == Progress::Ready {
            let started = self.started.clone();
            self.close_unless(|subject| match subject {
                Subject::Terminal(id) => list.get(id).is_some() || started.contains(id),
                _ => true,
            });
        }
        let runs_script = |id: &String| {
            if self.started.contains(id) {
                return true;
            }
            let mut terminals = scripts.iter().map(|script| &script.terminal_id);
            terminals.any(|own| own.as_ref().and_then(Option::as_ref) == Some(id))
        };
        let all = list.terminals.iter().map(|terminal| &terminal.id);
        let mut news: Vec<_> = all.filter(|id| !runs_script(id)).collect();
        news.sort();
        for id in news {
            self.add(Subject::Terminal(id.clone()));
        }
    }

    /// From left to right.
    pub fn shown<'a>(
        &self,
        agent: impl Fn(&str) -> Option<&'a Agent>,
        terminals: &terminals::List,
        subagents: &subagents::Shown,
    ) -> Vec<Tab> {
        let tab = |subject: &Subject| {
            let is_selected = self.selected.as_ref() == Some(subject);
            let plain = |title| Tab {
                title: Some(title),
                state: None,
                provider: None,
                is_unsaved: false,
                last_activity: None,
                is_selected,
                subject: subject.clone(),
            };
            let subject = subject.clone();
            match &subject {
                Subject::Agent(id) => {
                    let agent = agent(id);
                    let said = agent.map(|agent| &agent.said);
                    Tab {
                        title: said.and_then(|said| own_title(said.title.as_deref()?)),
                        state: agent.map(State::of),
                        provider: said.map(|said| said.provider.clone()),
                        last_activity: said.and_then(|said| Time::parse(&said.updated_at)),
                        is_selected,
                        is_unsaved: false,
                        subject,
                    }
                }
                Subject::Terminal(id) => {
                    let terminal = terminals.get(id);
                    let label = terminal.and_then(|terminal| terminal.label());
                    let is_known = terminal.is_some() || terminals.progress == Progress::Ready;
                    Tab {
                        title: is_known.then(|| label.unwrap_or("Terminal").into()),
                        state: terminal.and_then(|terminal| terminal.mark).map(State::from),
                        provider: None,
                        last_activity: None,
                        is_selected,
                        is_unsaved: false,
                        subject,
                    }
                }
                Subject::Subagent(key) => {
                    let known = subagents.get(&key.agent, &key.id);
                    let row = known.map(Row::of_provider);
                    // Until more is known, that of the agent is the best guess.
                    let starter = agent(&key.agent).map(|agent| &agent.said.provider);
                    let provider = row.as_ref().map(|row| &row.provider);
                    Tab {
                        provider: provider.or(starter).cloned(),
                        state: row.as_ref().map(|row| row.state),
                        title: known.map(|known| title_of(known).into()),
                        last_activity: None,
                        is_selected,
                        is_unsaved: false,
                        subject,
                    }
                }
                Subject::Draft(id) => {
                    let prompt = self.starting.get(id);
                    let named = prompt.filter(|prompt| !prompt.is_empty());
                    Tab {
                        provider: None,
                        title: Some(named.map_or("New Agent", |prompt| prompt).into()),
                        state: prompt.map(|_| State::Running),
                        last_activity: None,
                        is_selected,
                        is_unsaved: false,
                        subject,
                    }
                }
                Subject::File(path) => plain(file_name(path).into()),
                Subject::Changes => plain("Diff".into()),
                Subject::Commit(sha) => plain(sha.chars().take(7).collect()),
            }
        };
        self.open.iter().map(tab).collect()
    }

    /// The first tab is to see until the user selects another one.
    fn add(&mut self, subject: Subject) {
        if self.open.contains(&subject) {
            return;
        }
        self.open.push(subject.clone());
        if self.selected.is_none() {
            self.show(Some(subject));
        }
    }

    fn close_unless(&mut self, stays: impl Fn(&Subject) -> bool) {
        for subject in self.open.clone() {
            if !stays(&subject) {
                self.remove(&subject);
            }
        }
    }

    /// The tab to the right takes its place, or the one to the left if it was the last.
    fn remove(&mut self, subject: &Subject) {
        let Some(at) = self.open.iter().position(|open| open == subject) else {
            return;
        };
        self.open.remove(at);
        self.recent.retain(|recent| recent != subject);
        match subject {
            Subject::Draft(id) => {
                self.starting.remove(id);
                self.setups.remove(id);
            }
            Subject::File(path) => drop(self.lines.remove(path)),
            Subject::Changes => self.changed = None,
            _ => {}
        }
        if self.selected.as_ref() == Some(subject) {
            let next = self.open.get(at).or(self.open.last());
            self.show(next.cloned());
        }
    }

    fn show(&mut self, subject: Option<Subject>) {
        if let Some(subject) = &subject {
            self.recent.retain(|recent| recent != subject);
            self.recent.insert(0, subject.clone());
            self.recent.truncate(Self::ALIVE);
        }
        self.selected = subject;
    }
}

fn title_of(subagent: &subagents::Subagent) -> &str {
    let said = [&subagent.said.description, &subagent.said.title];
    let mut says = said.into_iter().flatten().map(|text| text.trim());
    says.find(|text| !text.is_empty()).unwrap_or("Subagent")
}

fn workspace_id(agent: &Agent) -> Option<&str> {
    agent
        .said
        .workspace_id
        .as_deref()
        .filter(|id| !id.is_empty())
}

/// The last part of a path that says something.
fn file_name(path: &str) -> &str {
    let mut parts = path.rsplit('/');
    parts.find(|part| !part.is_empty()).unwrap_or(path)
}

/// The original starts agents with a name that says nothing.
pub fn own_title(title: &str) -> Option<String> {
    let title = title.trim();
    let says_nothing = title.is_empty() || title.to_lowercase() == "new agent";
    (!says_nothing).then(|| title.into())
}

const LEAST: f32 = 64.;
const MOST: f32 = 160.;
/// The icon, what is between it and the title, and the space at both ends.
const AROUND_TITLE: f32 = 14. + 4. + 2. * 8.;
const GAP: f32 = 4.;
const ROW_PADDING: f32 = 4.;

/// Whether not even the narrowest tabs fit into the row.
pub fn row_scrolls(room: f32, tabs: usize) -> bool {
    room_of_tabs(room, tabs) < LEAST * tabs as f32
}

fn room_of_tabs(room: f32, tabs: usize) -> f32 {
    let gaps = tabs.saturating_sub(1) as f32 * GAP;
    (room - ROW_PADDING * 2. - gaps).max(0.)
}

/// Shares the row among its tabs, of which each is as wide as its title needs. If there is not
/// enough room they all get narrower, and in the end the row scrolls. All sizes are in points.
pub fn tab_widths(room: f32, titles: &[f32]) -> Vec<f32> {
    let count = titles.len();
    let is_scrolling = row_scrolls(room, count);
    let room = room_of_tabs(room, count);
    let wanted = titles
        .iter()
        .map(|title| (AROUND_TITLE + title).clamp(LEAST, MOST));
    let (total, least) = (wanted.clone().sum::<f32>(), LEAST * count as f32);
    let less = if !is_scrolling && total > room {
        (total - room) / (total - least)
    } else {
        0.
    };
    let width = |wanted: f32| (wanted - (wanted - LEAST) * less).round();
    wanted.map(width).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::key::HostId;
    use crate::testing::agent;

    fn own(ids: &[&str]) -> Vec<Subject> {
        let agent = |id: &&str| Subject::Agent((*id).into());
        ids.iter().map(agent).collect()
    }

    fn of(id: &str) -> Subject {
        Subject::Agent(id.into())
    }

    fn terminal(id: &str) -> terminals::Terminal {
        terminals::Terminal {
            id: id.into(),
            name: format!("name of {id}"),
            title: None,
            mark: None,
        }
    }

    fn list(progress: Progress, ids: &[&str]) -> terminals::List {
        terminals::List {
            progress,
            terminals: ids.iter().map(|id| terminal(id)).collect(),
        }
    }

    fn none_yet() -> terminals::List {
        terminals::List::default()
    }

    fn none_inside() -> subagents::Shown {
        subagents::Shown::default()
    }

    fn inside(id: &str, description: &str) -> subagents::Subagent {
        let said = json!({
            "id": id, "parentAgentId": "a", "provider": "mock", "title": "Explore",
            "description": description, "status": "failed", "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z", "toolCallId": null,
        });
        subagents::Subagent {
            said: serde_json::from_value(said).unwrap(),
            is_put_away: true,
        }
    }

    fn tabs() -> Tabs {
        Tabs::new(WorkspaceKey {
            host: HostId("host".into()),
            id: "here".into(),
        })
    }

    #[test]
    fn every_agent_of_the_workspace_gets_a_tab() {
        let mut tabs = tabs();
        let none = json!({});
        let mut agents = vec![
            agent("late", "here", 3, &none),
            agent("early", "here", 1, &none),
            agent("elsewhere", "there", 1, &none),
            agent(
                "archived",
                "here",
                1,
                &json!({ "archivedAt": "2026-01-01T00:02:00.000Z" }),
            ),
            agent("hidden", "here", 1, &json!({ "background": true })),
            agent(
                "helper",
                "here",
                2,
                &json!({ "labels": { "paseo.parent-agent-id": "early" } }),
            ),
        ];
        tabs.follow(agents.iter(), false);
        assert_eq!(tabs.open(), own(&["early", "late"]));
        assert_eq!(tabs.selected(), Some(&of("early")));
        // A new one comes last, however old it is.
        agents.push(agent("older", "here", 0, &none));
        tabs.follow(agents.iter(), true);
        assert_eq!(tabs.open(), own(&["early", "late", "older"]));
        tabs.select(&of("helper"));
        assert_eq!(tabs.selected(), Some(&of("early")));
        // The user can still open what gets none by itself.
        tabs.go_to(of("helper"));
        tabs.follow(agents.iter(), true);
        assert_eq!(tabs.open(), own(&["early", "late", "older", "helper"]));
        assert_eq!(tabs.selected(), Some(&of("helper")));
    }

    #[test]
    fn the_tab_of_a_gone_agent_closes() {
        let mut tabs = tabs();
        let none = json!({});
        let all = ["a", "b", "c"].map(|id| agent(id, "here", 1, &none));
        tabs.follow(all.iter(), true);
        tabs.select(&of("b"));
        let left = |ids: &[&str]| -> Vec<Agent> {
            let is_left = |agent: &&Agent| ids.contains(&&*agent.said.id);
            all.iter().filter(is_left).cloned().collect()
        };
        // It may only be missing because the rest has not come yet.
        tabs.follow(left(&["a"]).iter(), false);
        assert_eq!(tabs.open(), own(&["a", "b", "c"]));
        tabs.follow(left(&["a", "c"]).iter(), true);
        assert_eq!(tabs.selected(), Some(&of("c")));
        tabs.follow(left(&["a"]).iter(), true);
        assert_eq!(tabs.selected(), Some(&of("a")));
        tabs.follow(left(&[]).iter(), true);
        assert_eq!((tabs.open().len(), tabs.selected()), (0, None));
    }

    #[test]
    fn a_closed_tab_comes_back_to_its_place() {
        let mut tabs = tabs();
        let none = json!({});
        let all = ["a", "b", "c", "d"].map(|id| agent(id, "here", 1, &none));
        let archived = json!({ "archivedAt": "2026-01-01T00:02:00.000Z" });
        let gone = ["a", "b", "c", "d"].map(|id| {
            let is_gone = id == "b" || id == "c";
            agent(id, "here", 1, if is_gone { &archived } else { &none })
        });
        tabs.follow(all.iter(), true);
        let closed = ["b", "c"].map(|id| tabs.closed(id, None, true));
        tabs.close(&[of("b"), of("c")]);
        tabs.leave("b");
        tabs.leave("c");
        // The daemon does not know it yet.
        tabs.follow(all.iter(), true);
        assert_eq!(tabs.open(), own(&["a", "d"]));
        tabs.follow(gone.iter(), true);
        assert!(!tabs.is_leaving("b"));

        for tab in &closed {
            tabs.reopen(tab);
        }
        assert_eq!(tabs.open(), own(&["a", "b", "c", "d"]));
        assert_eq!(tabs.selected(), Some(&of("c")));
        // They are archived a little longer.
        tabs.follow(gone.iter(), true);
        assert_eq!(tabs.open().len(), 4);
        tabs.close(&[of("a"), of("b"), of("c")]);
        tabs.reopen(&closed[1]);
        assert_eq!(
            tabs.open(),
            own(&["d", "c"]),
            "without its neighbor, by its number"
        );
        tabs.reopen(&closed[1]);
        assert_eq!(tabs.open().len(), 2);
    }

    #[test]
    fn an_agent_that_was_not_archived_gets_a_tab_again() {
        let mut tabs = tabs();
        let none = json!({});
        let all = ["a", "b"].map(|id| agent(id, "here", 1, &none));
        tabs.follow(all.iter(), true);
        tabs.close(&[of("a")]);
        tabs.leave("a");
        tabs.follow(all.iter(), true);
        tabs.stays("a");
        tabs.follow(all.iter(), true);
        assert_eq!(tabs.open(), own(&["b", "a"]));
    }

    #[test]
    fn a_link_opens_an_agent_that_is_not_known_yet() {
        let mut tabs = tabs();
        tabs.go_to(of("asked"));
        tabs.follow([].iter(), true);
        assert_eq!(tabs.open(), own(&["asked"]));
        assert_eq!(
            tabs.shown(|_| None, &none_yet(), &none_inside())[0].title,
            None
        );
        let none = json!({});
        tabs.follow([agent("asked", "here", 1, &none)].iter(), true);
        tabs.follow([].iter(), true);
        assert!(tabs.open().is_empty());
    }

    #[test]
    fn terminals_get_tabs_after_what_is_there() {
        let mut tabs = tabs();
        let none = json!({});
        tabs.follow([agent("a", "here", 1, &none)].iter(), true);
        let script = |terminal: Value| -> WorkspaceScriptPayload {
            let script = json!({
                "scriptName": "dev", "type": "script", "hostname": "", "port": null,
                "proxyUrl": null, "lifecycle": "running", "health": null, "exitCode": null,
                "terminalId": terminal,
            });
            serde_json::from_value(script).unwrap()
        };
        let scripts = [script(json!("2")), script(json!(null))];
        let all = list(Progress::Loading, &["3", "2", "1"]);
        tabs.follow_terminals(&all, &scripts);
        let terminal = |id: &str| Subject::Terminal(id.into());
        assert_eq!(tabs.open(), [of("a"), terminal("1"), terminal("3")]);
        assert_eq!(tabs.selected(), Some(&of("a")));
        // The user can still see what a script does.
        tabs.go_to(terminal("2"));
        tabs.follow_terminals(&list(Progress::Ready, &["1", "2"]), &scripts);
        assert_eq!(tabs.open(), [of("a"), terminal("1"), terminal("2")]);
        // Neither closes the tabs of the other.
        tabs.follow([].iter(), true);
        assert_eq!(tabs.open(), [terminal("1"), terminal("2")]);
        // While the list is loaded anew, nothing closes.
        tabs.follow_terminals(&list(Progress::Loading, &[]), &[]);
        assert_eq!(tabs.open().len(), 2);
        tabs.follow_terminals(&list(Progress::Ready, &[]), &[]);
        assert_eq!((tabs.open().len(), tabs.selected()), (0, None));
    }

    #[test]
    fn a_draft_becomes_its_agent_in_the_same_place() {
        let mut tabs = tabs();
        let none = json!({});
        let agents = ["a", "b"].map(|id| agent(id, "here", 1, &none));
        let draft = Subject::Draft("d".into());
        tabs.follow(agents[..1].iter(), true);
        tabs.go_to(draft.clone());
        tabs.go_to(Subject::Terminal("t".into()));
        tabs.select(&draft);
        tabs.follow(agents[..1].iter(), true);
        let shown = |tabs: &Tabs| {
            let tab = tabs
                .shown(|_| None, &none_yet(), &none_inside())
                .swap_remove(1);
            (tab.title.unwrap_or_default(), tab.state)
        };
        assert_eq!(shown(&tabs), ("New Agent".into(), None));

        tabs.start("d", " Say hello ");
        assert_eq!(shown(&tabs), ("Say hello".into(), Some(State::Running)));
        // It would get a tab of its own beside the one that it is about to have.
        tabs.follow(agents.iter(), true);
        assert_eq!(tabs.open().len(), 3);
        tabs.did_not_start("d");
        assert_eq!(shown(&tabs), ("New Agent".into(), None));

        tabs.start("d", "");
        assert_eq!(shown(&tabs), ("New Agent".into(), Some(State::Running)));
        tabs.started("d", "b");
        tabs.follow(agents.iter(), true);
        let terminal = Subject::Terminal("t".into());
        assert_eq!(tabs.open(), [of("a"), of("b"), terminal.clone()]);
        assert_eq!(tabs.selected(), Some(&of("b")));
        assert_eq!(tabs.alive(), [of("b"), terminal, of("a")]);
    }

    #[test]
    fn the_agent_of_a_closed_draft_gets_a_tab_as_any_other() {
        let mut tabs = tabs();
        let draft = Subject::Draft("d".into());
        tabs.go_to(draft.clone());
        tabs.start("d", "Go");
        tabs.close(&[draft]);
        tabs.started("d", "a");
        assert!(tabs.open().is_empty());
        tabs.follow([agent("a", "here", 1, &json!({}))].iter(), true);
        assert_eq!(tabs.open(), own(&["a"]));
    }

    #[test]
    fn the_tab_of_a_script_that_starts_waits_for_the_next_list() {
        let mut tabs = tabs();
        let before = list(Progress::Ready, &[]);
        tabs.go_to_started("t".into());
        tabs.follow_terminals(&before, &[]);
        assert_eq!(tabs.selected(), Some(&Subject::Terminal("t".into())));
        tabs.forget_started();
        tabs.follow_terminals(&list(Progress::Ready, &["t"]), &[]);
        assert_eq!(tabs.open().len(), 1);
        tabs.follow_terminals(&before, &[]);
        assert!(tabs.open().is_empty());
    }

    #[test]
    fn a_terminal_always_has_a_title_once_the_list_is_there() {
        let mut tabs = tabs();
        tabs.go_to(Subject::Terminal("t".into()));
        let title =
            |list: &terminals::List| tabs.shown(|_| None, list, &none_inside())[0].title.clone();
        assert_eq!(title(&none_yet()), None);
        assert_eq!(title(&list(Progress::Ready, &[])).unwrap(), "Terminal");
        let mut own = list(Progress::Ready, &["t"]);
        assert_eq!(title(&own).unwrap(), "name of t");
        let terminal = terminals::Terminal {
            title: Some(" ".into()),
            mark: Some(terminals::Mark::Finished),
            ..terminal("t")
        };
        own.terminals = [terminal].into();
        assert_eq!(title(&own).unwrap(), "Terminal");
        assert_eq!(
            tabs.shown(|_| None, &own, &none_inside())[0].state,
            Some(State::Attention)
        );
    }

    #[test]
    fn a_subagent_of_a_provider_keeps_its_tab() {
        let mut tabs = tabs();
        for id in ["known", "other", "unknown"] {
            let (agent, id) = ("a".into(), id.into());
            tabs.go_to(Subject::Subagent(SubagentKey { agent, id }));
        }
        tabs.follow([].iter(), true);
        tabs.follow_terminals(&list(Progress::Ready, &[]), &[]);
        let all = [inside("known", " Look around "), inside("other", "")];
        let all = subagents::Shown::new(true, all);
        let shown = tabs.shown(|_| None, &none_yet(), &all);
        let titles: Vec<_> = shown.iter().map(|tab| tab.title.as_deref()).collect();
        assert_eq!(titles, [Some("Look around"), Some("Explore"), None]);
        assert_eq!(shown[0].state, Some(State::Failed));
        assert_eq!((shown[2].state, &shown[2].provider), (None, &None));
    }

    #[test]
    fn a_look_through_files_leaves_one_tab() {
        let spot = |path, line| FileSpot::new(path, line, None).unwrap();
        let file = |path: &str| Subject::File(path.into());
        let mut tabs = tabs();
        tabs.go_to_file(&spot("a", Some(3)));
        tabs.go_to(Subject::Terminal("t".into()));
        // What is to see is no file.
        tabs.look_at_file(&spot("b", None));
        let terminal = Subject::Terminal("t".into());
        assert_eq!(tabs.open(), [file("a"), terminal.clone(), file("b")]);
        // This one is open already.
        tabs.look_at_file(&spot("a", None));
        assert_eq!(tabs.selected(), Some(&file("a")));
        tabs.look_at_file(&spot("c", None));
        assert_eq!(tabs.open(), [file("c"), terminal, file("b")]);
        assert_eq!(tabs.selected(), Some(&file("c")));
        assert!(!tabs.alive().contains(&file("a")));
    }

    #[test]
    fn a_file_has_one_tab_for_all_its_lines() {
        let spot = |path, start, end| FileSpot::new(path, start, end).unwrap();
        let mut tabs = tabs();
        tabs.go_to_file(&spot(" src\\a.rs ", Some(3), Some(5)));
        tabs.go_to_file(&spot("b/", None, None));
        assert_eq!(tabs.lines("src/a.rs").unwrap().end, Some(5));
        tabs.go_to_file(&spot("src/a.rs", Some(3), Some(2)));
        let end = tabs.lines("src/a.rs").map(|lines| lines.end);
        assert_eq!(end, Some(None));
        let file = |path: &str| Subject::File(path.into());
        assert_eq!(tabs.open(), [file("src/a.rs"), file("b/")]);
        assert_eq!(tabs.selected(), Some(&file("src/a.rs")));
        tabs.follow([].into_iter(), true);
        tabs.follow_terminals(&list(Progress::Ready, &[]), &[]);
        let titles = tabs
            .shown(|_| None, &none_yet(), &Default::default())
            .into_iter();
        let titles: Vec<_> = titles.filter_map(|tab| tab.title).collect();
        assert_eq!(titles, ["a.rs", "b"]);
        tabs.close(&[file("src/a.rs")]);
        assert_eq!(tabs.lines("src/a.rs"), None);
        assert_eq!(FileSpot::new("  ", Some(1), None), None);
        assert_eq!(spot("a", Some(0), Some(2)).lines(), None);
    }

    #[test]
    fn only_the_last_tabs_stay_as_they_are() {
        let mut tabs = tabs();
        for id in ["a", "b", "c", "d"] {
            tabs.go_to(of(id));
        }
        assert_eq!(tabs.alive(), own(&["d", "c", "b"]));
        tabs.select(&of("b"));
        assert_eq!(tabs.alive(), own(&["b", "d", "c"]));
        tabs.follow([].iter(), true);
        assert_eq!(tabs.open().len(), 4, "the user asked for them");
    }

    #[test]
    fn a_tab_shows_a_title_that_says_something() {
        let mut tabs = tabs();
        for (title, shown) in [
            (json!(" Fix it "), Some("Fix it")),
            (json!("New Agent"), None),
            (json!(" "), None),
            (json!(null), None),
        ] {
            let agent = agent("a", "here", 1, &json!({ "title": title }));
            tabs.follow([&agent].into_iter(), true);
            let tab = &tabs.shown(|_| Some(&agent), &none_yet(), &none_inside())[0];
            assert_eq!(tab.title.as_deref(), shown);
            assert_eq!(tab.state, Some(State::Done));
            assert!(tab.is_selected);
        }
    }

    #[test]
    fn tabs_share_the_room() {
        assert_eq!(tab_widths(500., &[]), [0.; 0]);
        assert_eq!(tab_widths(500., &[10., 60., 400.]), [64., 94., 160.]);
        // Each gives up the same part of what it has beyond the least.
        assert_eq!(tab_widths(272., &[10., 60., 400.]), [64., 79., 113.]);
        // Below that, they scroll at their full width.
        assert_eq!(tab_widths(200., &[10., 60., 400.]), [64., 94., 160.]);
    }
}
