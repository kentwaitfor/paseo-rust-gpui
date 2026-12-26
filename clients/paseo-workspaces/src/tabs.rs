//! The tabs of an open workspace: one for each of its agents and terminals, those for the agents
//! that the user is about to start, and those of files that the user opened, of what changed in
//! the workspace, and of commits.
//!
//! The original has more kinds of them. How tabs are in panes beside each other is in `paned_tabs`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use paseo_client::chat::Time;
use paseo_client::directory::{Agent, Progress};
use paseo_client::subagents::{self, SubagentKey};
use paseo_client::terminals;
use paseo_protocol::WorkspaceScriptPayload;

use crate::activity::{Agents, counts_for, is_started_here, workspace_of};
use crate::closed::ClosedTab;
use crate::draft_setup::DraftSetup;
use crate::explorer::ExplorerView;
use crate::key::WorkspaceKey;
use crate::paned_tabs::{Closes, PanedTabs};
use crate::panes::{PaneId, Panes};
use crate::state::State;
use crate::subagents::Row;
use crate::tab_sheets::TabSheet;
use crate::worktree_setup::Status;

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
    Changes(ChangesTab),
    Commit(String),
    /// How the worktree with this ID was prepared.
    Setup(String),
    /// The files of the workspace, or what changed in it or its pull request says.
    View(ExplorerView),
    /// Web pages, by the client's own ID for their tab.
    Browser(String),
    /// Where the user picks what to open. There can be several.
    New(u64),
}

/// Which of the tabs with all changes. The user can open several, and each goes to a file of its own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ChangesTab(Option<String>);

impl ChangesTab {
    const FIRST: &str = "working_diff";

    /// By the name that is kept.
    pub(crate) fn named(name: &str) -> Self {
        Self((name != Self::FIRST).then(|| name.into()))
    }

    pub fn name(&self) -> &str {
        self.0.as_deref().unwrap_or(Self::FIRST)
    }

    pub const fn is_first(&self) -> bool {
        self.0.is_none()
    }
}

impl Subject {
    /// The tab with all changes, if there is only one.
    pub const CHANGES: Self = Self::Changes(ChangesTab(None));

    /// Whether its tab is there after the next start.
    pub(crate) const fn lasts(&self) -> bool {
        !matches!(self, Self::Commit(_) | Self::New(_))
    }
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

/// What has a tab, in which pane, and which of them are to see.
#[derive(Debug, Clone, PartialEq)]
pub struct Tabs {
    workspace: WorkspaceKey,
    pub(crate) paned: PanedTabs,
    /// What a narrow window shows over them. They are gone after the next start.
    pub(crate) sheets: Vec<TabSheet>,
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
    pub(crate) changed: BTreeMap<ChangesTab, WantedFile>,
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
    /// Of web pages, once somebody told it.
    pub address: Option<String>,
    pub is_selected: bool,
    /// Holds something that the user wrote and that is lost with the tab.
    pub is_unsaved: bool,
    /// Only of a setup that has one.
    pub setup: Option<Status>,
    /// Only of an agent.
    pub last_activity: Option<Time>,
}

/// What tabs say of the folder of the workspace.
#[derive(Debug, Clone, Default)]
pub struct ToldOfTree {
    /// How it was prepared, if it is a worktree.
    pub setup: Option<Status>,
    /// What the tab of the pull request is called. `None` while that is not known.
    pub request: Option<String>,
}

impl Tabs {
    pub fn new(workspace: WorkspaceKey) -> Self {
        Self {
            workspace,
            paned: PanedTabs::default(),
            sheets: vec![],
            asked: BTreeSet::new(),
            leaving: BTreeSet::new(),
            starting: BTreeMap::new(),
            setups: BTreeMap::new(),
            started: BTreeSet::new(),
            lines: BTreeMap::new(),
            changed: BTreeMap::new(),
        }
    }

    /// As they were when the app ran last.
    pub(crate) fn kept(
        workspace: WorkspaceKey,
        paned: PanedTabs,
        asked: BTreeSet<String>,
        setups: BTreeMap<String, DraftSetup>,
        lines: BTreeMap<String, Lines>,
        changed: BTreeMap<ChangesTab, WantedFile>,
    ) -> Self {
        Self {
            workspace,
            paned,
            sheets: vec![],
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
        self.paned.is_kept_as(&other.paned)
            && (&self.asked, &self.lines, &self.changed)
                == (&other.asked, &other.lines, &other.changed)
    }

    /// The agents that the user asked for.
    pub(crate) fn asked(&self) -> impl Iterator<Item = &String> {
        self.asked.iter()
    }

    pub fn workspace(&self) -> &WorkspaceKey {
        &self.workspace
    }

    /// What the pane with the focus shows.
    pub fn selected(&self) -> Option<&Subject> {
        self.paned.selected()
    }

    /// Those of all panes, without the explorer.
    pub fn open(&self) -> Vec<Subject> {
        let panes = self.paned.panes().open().into_iter();
        panes
            .flat_map(|pane| self.paned.row(pane))
            .cloned()
            .collect()
    }

    /// Those of the pane with the focus, from left to right.
    pub fn row(&self) -> &[Subject] {
        self.paned.row(self.paned.panes().focused())
    }

    pub fn has(&self, subject: &Subject) -> bool {
        self.paned.pane_of(subject).is_some()
    }

    /// The agents that have a tab or are in a sheet.
    pub fn agents(&self) -> impl Iterator<Item = &String> {
        let sheets = self.sheets.iter().map(TabSheet::subject);
        self.paned
            .all()
            .chain(sheets)
            .filter_map(|open| match open {
                Subject::Agent(id) => Some(id),
                _ => None,
            })
    }

    /// The agents that are not there yet.
    pub fn drafts(&self) -> impl Iterator<Item = &String> {
        self.paned.all().filter_map(|open| match open {
            Subject::Draft(id) => Some(id),
            _ => None,
        })
    }

    /// The tabs that are to see, those that were before them, and what is in sheets. All others start
    /// anew when the user comes back to them.
    pub fn alive(&self) -> impl Iterator<Item = &Subject> {
        let sheets = self.sheets.iter().map(TabSheet::subject);
        self.paned.alive().chain(sheets)
    }

    pub fn select(&mut self, subject: &Subject) {
        self.paned.select(subject);
        self.uncover();
    }

    /// Goes to it. It gets a tab if it has none, whatever is known of it.
    pub fn go_to(&mut self, subject: Subject) {
        self.want(&subject);
        self.paned.add(subject.clone());
        self.paned.select(&subject);
        self.uncover();
    }

    /// The user asked for it.
    pub(crate) fn want(&mut self, subject: &Subject) {
        if let Subject::Agent(id) = subject {
            self.asked.insert(id.clone());
            self.leaving.remove(id);
        }
    }

    /// Opens it behind what is to see, in the pane that the workspace started with, or in the first one
    /// if that is gone.
    pub fn open_behind(&mut self, subject: Subject) {
        self.paned.add_in(&PaneId(Panes::MAIN.into()), subject);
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
        self.point_at(file);
    }

    pub(crate) fn point_at(&mut self, file: &FileSpot) {
        match file.lines {
            Some(lines) => self.lines.insert(file.path.clone(), lines),
            None => self.lines.remove(&file.path),
        };
    }

    /// The files that the user picked last to see their changes, by the tabs for that.
    pub fn changed_files(&self) -> &BTreeMap<ChangesTab, WantedFile> {
        &self.changed
    }

    /// The tab with all changes that somebody finds who looks for one.
    pub(crate) fn changes(&self) -> Subject {
        let mut all = self.paned.all();
        let own = all.find(|own| matches!(own, Subject::Changes(_)));
        own.cloned().unwrap_or(Subject::CHANGES)
    }

    /// Another one of these, which is not open yet.
    pub fn new_changes(&self) -> Subject {
        let more = (2..).map(|number| format!("{}_{number}", ChangesTab::FIRST));
        let mut all = [Subject::CHANGES]
            .into_iter()
            .chain(more.map(|name| Subject::Changes(ChangesTab(Some(name)))));
        all.find(|own| !self.has(own))
            .expect("there are fewer tabs than numbers")
    }

    /// Where the user went last in an open file.
    pub fn lines(&self, path: &str) -> Option<Lines> {
        self.lines.get(path).copied()
    }

    /// The user is done with these.
    pub fn close(&mut self, subjects: &[Subject]) {
        self.close_unless(Closes::ByUser, |subject| !subjects.contains(subject));
    }

    /// The tab of an agent as it is now, for [`Self::reopen`]. `is_archived` says whether the agent is
    /// archived when it closes.
    pub fn closed(&self, id: &str, was: Option<&Agent>, is_archived: bool) -> ClosedTab {
        ClosedTab {
            agent: id.into(),
            is_archived,
            was: was.cloned().map(Arc::new),
            place: self.paned.place_of(&Subject::Agent(id.into())),
        }
    }

    /// Goes to it, where it was before. It stays even if the agent is still archived.
    pub fn reopen(&mut self, tab: &ClosedTab) {
        let own = Subject::Agent(tab.agent.clone());
        if let Some(place) = &tab.place {
            self.paned.put_back(&own, place);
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
        if self.has(&draft) {
            self.convert(&draft, &Subject::Agent(id.clone()));
            self.asked.insert(id);
        }
    }

    /// A new agent takes over the tab of this one.
    pub fn start_anew(&mut self, agent: &str, draft: &str, setup: Option<DraftSetup>) {
        self.asked.remove(agent);
        if let Some(setup) = setup {
            self.setups.insert(draft.into(), setup);
        }
        let (agent, draft) = (Subject::Agent(agent.into()), Subject::Draft(draft.into()));
        self.replace(&agent, &draft);
    }

    /// Takes over which agents there are. `is_complete` is false while more are to come. An agent
    /// that another one started in the same workspace gets no tab by itself, but keeps the one it
    /// has. While one of the user's own starts, no other gets a tab, because it can be that one.
    pub fn follow<'a>(&mut self, agents: impl Iterator<Item = &'a Agent>, is_complete: bool) {
        let agents: Agents<'_> = agents.map(|agent| (&*agent.said.id, agent)).collect();
        let before = self.paned.clone();
        self.follow_all(&agents, is_complete);
        self.paned.stay_as(&before);
    }

    fn follow_all(&mut self, agents: &Agents<'_>, is_complete: bool) {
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
            self.close_unless(Closes::ByItself, |subject| match subject {
                Subject::Agent(id) => is_here(id) || asked.contains(id),
                // These stay until the user closes them, as in the original.
                _ => true,
            });
            let get = |id: &str| agents.get(id).copied();
            let host = self.workspace.host.clone();
            self.close_sheets_unless(|sheet| match sheet.subject() {
                // It gets a tab if no other agent started it.
                Subject::Agent(id) => {
                    is_here(id) && get(id).is_some_and(|own| is_started_here(own, &host, get))
                }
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
                counts_for(agent, agents, &self.workspace.host) == Some(&*self.workspace.id)
                    && !self.leaving.contains(&agent.said.id)
            })
            .collect();
        news.sort_by_key(|agent| (Time::parse(&agent.said.created_at), &agent.said.id));
        for agent in news {
            self.paned.add(Subject::Agent(agent.said.id.clone()));
        }
    }

    /// Takes over which terminals there are. Those that run one of the workspace's scripts get no
    /// tab by themselves.
    pub fn follow_terminals(&mut self, list: &terminals::List, scripts: &[WorkspaceScriptPayload]) {
        let before = self.paned.clone();
        if list.progress == Progress::Ready {
            let started = self.started.clone();
            self.close_unless(Closes::ByItself, |subject| match subject {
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
            self.paned.add(Subject::Terminal(id.clone()));
        }
        self.paned.stay_as(&before);
    }

    /// The tabs of a pane, from left to right.
    pub fn shown<'a>(
        &self,
        pane: &PaneId,
        agent: impl Fn(&str) -> Option<&'a Agent>,
        terminals: &terminals::List,
        subagents: &subagents::Shown,
        told: &ToldOfTree,
    ) -> Vec<Tab> {
        let selected = self.paned.selected_in(pane);
        let tab = |subject: &Subject| {
            let tab = self.tab_of(subject, &agent, terminals, subagents, told);
            Tab {
                is_selected: selected == Some(subject),
                ..tab
            }
        };
        self.paned.row(pane).iter().map(tab).collect()
    }

    /// What a tab of this would show, whether there is one or not. It is not selected.
    pub fn tab_of<'a>(
        &self,
        subject: &Subject,
        agent: impl Fn(&str) -> Option<&'a Agent>,
        terminals: &terminals::List,
        subagents: &subagents::Shown,
        told: &ToldOfTree,
    ) -> Tab {
        let (setup, request) = (told.setup, told.request.clone());
        let is_selected = false;
        let plain = |title| Tab {
            title: Some(title),
            state: None,
            provider: None,
            address: None,
            is_unsaved: false,
            setup: None,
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
                    address: None,
                    setup: None,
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
                    address: None,
                    setup: None,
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
                    address: None,
                    setup: None,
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
                    address: None,
                    setup: None,
                    subject,
                }
            }
            Subject::File(path) => plain(file_name(path).into()),
            Subject::Changes(_) => plain("Diff".into()),
            Subject::Commit(sha) => plain(sha.chars().take(7).collect()),
            Subject::Setup(_) => Tab {
                setup,
                state: (setup == Some(Status::Running)).then_some(State::Running),
                ..plain("Setup".into())
            },
            Subject::View(ExplorerView::Files) => plain("Files".into()),
            Subject::View(ExplorerView::Changes) => plain("Changes".into()),
            Subject::View(ExplorerView::PullRequest) => Tab {
                title: request,
                ..plain(String::new())
            },
            // What the page says is known only where the pages are.
            Subject::Browser(_) => plain("Browser".into()),
            Subject::New(_) => plain("New tab".into()),
        }
    }

    fn close_unless(&mut self, closes: Closes, stays: impl Fn(&Subject) -> bool) {
        let all: Vec<_> = self.paned.all().cloned().collect();
        for subject in all {
            if !stays(&subject) {
                self.remove(&subject, closes);
            }
        }
    }

    pub(crate) fn remove(&mut self, subject: &Subject, closes: Closes) {
        self.paned.remove(subject, closes);
        self.forget(subject);
    }

    /// Forgets what is only known of something that is open.
    pub(crate) fn forget(&mut self, subject: &Subject) {
        if self.has(subject) || self.sheets.iter().any(|sheet| sheet.subject() == subject) {
            return;
        }
        match subject {
            Subject::Agent(id) => drop(self.asked.remove(id)),
            Subject::Draft(id) => {
                self.starting.remove(id);
                self.setups.remove(id);
            }
            Subject::File(path) => drop(self.lines.remove(path)),
            Subject::Changes(tab) => drop(self.changed.remove(tab)),
            _ => {}
        }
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

/// How a row shows its tabs.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedRow {
    pub widths: Vec<f32>,
    /// There is not enough room for them.
    pub scrolls: bool,
}

/// Shares the row among its tabs, of which each is as wide as its title needs. If there is not
/// enough room they all get narrower, and in the end the row scrolls. On a phone it scrolls at once.
/// All sizes are in points.
pub fn share_row(room: f32, titles: &[f32], is_compact: bool) -> SharedRow {
    let count = titles.len();
    let gaps = count.saturating_sub(1) as f32 * GAP;
    let room = (room - ROW_PADDING * 2. - gaps).max(0.);
    let wanted = titles
        .iter()
        .map(|title| (AROUND_TITLE + title).clamp(LEAST, MOST));
    let (total, least) = (wanted.clone().sum::<f32>(), LEAST * count as f32);
    let scrolls = room < if is_compact { total } else { least };
    let less = if !scrolls && total > room {
        (total - room) / (total - least)
    } else {
        0.
    };
    let width = |wanted: f32| (wanted - (wanted - LEAST) * less).round();
    SharedRow {
        widths: wanted.map(width).collect(),
        scrolls,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::key::HostId;
    use crate::side_pane::{OpensIn, Wish};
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

    fn main() -> PaneId {
        PaneId(Panes::MAIN.into())
    }

    fn alive(tabs: &Tabs) -> Vec<Subject> {
        // The explorer always shows one of its trees here.
        let is_of_pane = |tab: &&Subject| !matches!(tab, Subject::View(_));
        tabs.alive().filter(is_of_pane).cloned().collect()
    }

    fn tabs() -> Tabs {
        Tabs::new(WorkspaceKey {
            host: HostId("host".into()),
            id: "here".into(),
        })
    }

    /// Whether there is only the tab where the user picks what to open.
    fn is_as_new(tabs: &Tabs) -> bool {
        matches!(tabs.open()[..], [Subject::New(_)]) && tabs.selected() == tabs.open().first()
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
        assert!(is_as_new(&tabs));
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
            tabs.shown(
                &main(),
                |_| None,
                &none_yet(),
                &none_inside(),
                &ToldOfTree::default()
            )[0]
            .title,
            None
        );
        let none = json!({});
        tabs.follow([agent("asked", "here", 1, &none)].iter(), true);
        tabs.follow([].iter(), true);
        assert!(is_as_new(&tabs));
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
        assert!(is_as_new(&tabs));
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
                .shown(
                    &main(),
                    |_| None,
                    &none_yet(),
                    &none_inside(),
                    &ToldOfTree::default(),
                )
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
        assert_eq!(alive(&tabs), [of("b"), terminal, of("a")]);
    }

    #[test]
    fn the_agent_of_a_closed_draft_gets_a_tab_as_any_other() {
        let mut tabs = tabs();
        let draft = Subject::Draft("d".into());
        tabs.go_to(draft.clone());
        tabs.start("d", "Go");
        tabs.close(&[draft]);
        tabs.started("d", "a");
        assert!(is_as_new(&tabs));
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
        assert!(is_as_new(&tabs));
    }

    #[test]
    fn a_terminal_always_has_a_title_once_the_list_is_there() {
        let mut tabs = tabs();
        tabs.go_to(Subject::Terminal("t".into()));
        let title = |list: &terminals::List| {
            tabs.shown(
                &main(),
                |_| None,
                list,
                &none_inside(),
                &ToldOfTree::default(),
            )[0]
            .title
            .clone()
        };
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
            tabs.shown(
                &main(),
                |_| None,
                &own,
                &none_inside(),
                &ToldOfTree::default()
            )[0]
            .state,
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
        let shown = tabs.shown(&main(), |_| None, &none_yet(), &all, &ToldOfTree::default());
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
        tabs.look_in(OpensIn::Main, &Wish::File(spot("b", None)), |_| true);
        let terminal = Subject::Terminal("t".into());
        assert_eq!(tabs.open(), [file("a"), terminal.clone(), file("b")]);
        // This one is open already.
        tabs.look_in(OpensIn::Main, &Wish::File(spot("a", None)), |_| true);
        assert_eq!(tabs.selected(), Some(&file("a")));
        tabs.look_in(OpensIn::Main, &Wish::File(spot("c", None)), |_| true);
        assert_eq!(tabs.open(), [file("c"), terminal, file("b")]);
        assert_eq!(tabs.selected(), Some(&file("c")));
        assert!(!alive(&tabs).contains(&file("a")));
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
            .shown(
                &main(),
                |_| None,
                &none_yet(),
                &Default::default(),
                &ToldOfTree::default(),
            )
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
        assert_eq!(alive(&tabs), own(&["d", "c", "b"]));
        tabs.select(&of("b"));
        assert_eq!(alive(&tabs), own(&["b", "d", "c"]));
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
            let tab = &tabs.shown(
                &main(),
                |_| Some(&agent),
                &none_yet(),
                &none_inside(),
                &ToldOfTree::default(),
            )[0];
            assert_eq!(tab.title.as_deref(), shown);
            assert_eq!(tab.state, Some(State::Done));
            assert!(tab.is_selected);
        }
    }

    #[test]
    fn tabs_share_the_room() {
        let row = |room, titles: &[f32], is_compact| {
            let row = share_row(room, titles, is_compact);
            (row.widths, row.scrolls)
        };
        let titles = [10., 60., 400.];
        let all = vec![64., 94., 160.];
        assert_eq!(row(500., &[], false), (vec![], false));
        assert_eq!(row(500., &titles, false), (all.clone(), false));
        // Each gives up the same part of what it has beyond the least.
        assert_eq!(row(272., &titles, false), (vec![64., 79., 113.], false));
        // Below that, they scroll at their full width.
        assert_eq!(row(200., &titles, false), (all.clone(), true));
        assert_eq!(row(272., &titles, true), (all.clone(), true));
        assert_eq!(row(500., &titles, true), (all, false));
    }
}
