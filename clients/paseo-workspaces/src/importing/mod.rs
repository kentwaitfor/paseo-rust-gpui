//! Importing a session: going on, as an agent, with what somebody did in the program of a provider.
//!
//! [`Importing`] is what the user has chosen and typed so far, with all that the daemon listed.
//! [`Importing::page`] tells what to show of it.

mod listings;
mod place;

use std::collections::BTreeMap;
use std::time::Duration;

pub use self::listings::{Attempt, Found, Question, Session, SessionKey};
use self::listings::{FIRST_PAGE, Known, Listings, next_page};
pub use self::place::{Project, describe, is_same, projects};
pub use paseo_client::sessions::Home;

/// What a daemon can do with sessions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Abilities {
    /// It tells which providers it has.
    pub lists: bool,
    pub searches: bool,
    /// It can import into a workspace that is there.
    pub fills_workspaces: bool,
}

/// The daemon whose sessions these are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub is_connected: bool,
    pub can: Abilities,
}

/// The workspace that the agent is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub workspace: String,
    pub folder: String,
}

/// What the user wants to do with the sessions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Goal {
    /// Each goes to the workspace of its own folder.
    #[default]
    Open,
    /// They are for this workspace.
    Fill(Scope),
    /// Each gets a new workspace.
    Begin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub id: String,
    pub label: Option<String>,
    pub is_enabled: bool,
}

/// What to ask a daemon to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    pub session: SessionKey,
    pub folder: String,
    pub home: Home,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Choosing,
    /// With the folder that the list was for.
    Running(SessionKey, Option<String>),
    Failed,
}

/// How long the list is. It starts anew for another folder or text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Paging {
    folder: Option<String>,
    text: String,
    limit: u32,
}

#[derive(Debug, Clone)]
pub struct Importing {
    target: Target,
    projects: Vec<Project>,
    goal: Goal,
    is_open: bool,
    /// Also those of other folders than the scope's.
    shows_all: bool,
    typed: String,
    /// What the user typed when they last paused.
    paused_at: String,
    /// Only the sessions of this one.
    provider: Option<String>,
    paging: Paging,
    /// By the folders that the daemon was asked about.
    providers: BTreeMap<Option<String>, Vec<Provider>>,
    listings: Listings,
    stage: Stage,
}

/// Something to say above the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    NotConnected,
    TooOld,
    NoProviders,
    Loading,
    NotImported,
}

impl Notice {
    pub const fn text(self) -> &'static str {
        match self {
            Self::NotConnected => "Connect to a host to import sessions",
            Self::TooOld => "Update the host to import sessions.",
            Self::NoProviders => "No importable providers are enabled.",
            Self::Loading => "Loading recent sessions...",
            Self::NotImported => "Could not import selected session.",
        }
    }
}

/// A provider that did not tell its sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub provider: String,
    pub label: String,
    pub why: Option<String>,
    /// It is asked again.
    pub is_running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub key: SessionKey,
    pub title: String,
    pub preview: String,
    /// Only where the sessions can be from several.
    pub folder: Option<String>,
    pub last_activity: paseo_client::chat::Time,
    pub is_importing: bool,
}

/// One of the things to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub provider: String,
    pub label: String,
}

/// What to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// Only sessions of the workspace's folder are in it.
    pub is_scoped: bool,
    pub notices: Vec<Notice>,
    pub problems: Vec<Problem>,
    /// Nothing to choose from if there are fewer than two.
    pub choices: Vec<Choice>,
    pub rows: Vec<Row>,
    /// Nothing can be imported right now.
    pub is_busy: bool,
    pub has_more: bool,
    pub is_refreshing: bool,
    /// What to say if there is nothing.
    pub empty: Option<String>,
}

impl Importing {
    /// How long the user has to pause before the daemon is asked.
    pub const PAUSE: Duration = Duration::from_millis(200);

    pub fn new() -> Self {
        Self {
            target: Target::default(),
            projects: vec![],
            goal: Goal::Open,
            is_open: false,
            shows_all: false,
            typed: String::new(),
            paused_at: String::new(),
            provider: None,
            paging: Paging {
                folder: None,
                text: String::new(),
                limit: FIRST_PAGE,
            },
            providers: BTreeMap::new(),
            listings: Listings::default(),
            stage: Stage::Choosing,
        }
    }

    pub fn open(&mut self, goal: Goal) {
        self.goal = goal;
        self.is_open = true;
        self.changed();
    }

    /// Forgets what the user typed and chose. What was listed stays.
    pub fn close(&mut self) {
        self.is_open = false;
        self.shows_all = false;
        self.typed.clear();
        self.paused_at.clear();
        self.provider = None;
        self.listings.want(vec![]);
        self.changed();
    }

    pub const fn target(&self) -> &Target {
        &self.target
    }

    pub fn follow(&mut self, target: Target, projects: Vec<Project>) {
        self.target = target;
        self.projects = projects;
        self.changed();
    }

    /// Which folder's providers it needs, if any.
    pub fn wants_providers(&self) -> Option<Option<&str>> {
        let is_wanted = self.is_open && self.target.is_connected && self.target.can.lists;
        is_wanted.then(|| self.folder())
    }

    /// The daemon told which providers there are for agents in this folder.
    pub fn set_providers(&mut self, folder: Option<String>, providers: Vec<Provider>) {
        self.providers.insert(folder, providers);
        self.changed();
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    pub fn set_text(&mut self, text: &str) {
        text.clone_into(&mut self.typed);
    }

    /// The user has not typed for [`Self::PAUSE`].
    pub fn pause(&mut self) {
        self.paused_at.clone_from(&self.typed);
        self.changed();
    }

    pub fn show_all(&mut self) {
        self.shows_all = true;
        self.changed();
    }

    pub fn load_more(&mut self) {
        self.paging.limit = next_page(self.paging.limit);
    }

    /// The one whose sessions are to see, if it is not all of them.
    pub fn provider(&self) -> Option<&str> {
        self.provider.as_deref()
    }

    pub fn choose_provider(&mut self, provider: Option<String>) {
        self.provider = provider;
        self.changed();
    }

    const fn scope(&self) -> Option<&Scope> {
        match &self.goal {
            Goal::Fill(scope) => Some(scope),
            Goal::Open | Goal::Begin => None,
        }
    }

    /// The folder whose sessions are listed. `None` if it is all of them.
    fn folder(&self) -> Option<&str> {
        let scope = self.scope().filter(|_| !self.shows_all);
        scope.map(|scope| &*scope.folder)
    }

    fn text(&self) -> &str {
        match self.target.can.searches {
            true => self.paused_at.trim(),
            false => "",
        }
    }

    /// What does not fit any more starts anew.
    fn changed(&mut self) {
        let (folder, text) = (self.folder(), self.text());
        if self.paging.folder.as_deref() != folder || self.paging.text != text {
            self.paging = Paging {
                folder: folder.map(Into::into),
                text: text.into(),
                limit: FIRST_PAGE,
            };
        }
        if let Some(chosen) = &self.provider
            && !self.enabled().any(|provider| provider.id == *chosen)
        {
            self.provider = None;
        }
    }

    const fn is_too_old(&self) -> bool {
        let can = self.target.can;
        !can.lists || self.scope().is_some() && !can.fills_workspaces
    }

    /// `None` as long as nobody knows them.
    fn told(&self) -> Option<&[Provider]> {
        let folder = self.folder().map(Into::into);
        self.providers.get(&folder).map(Vec::as_slice)
    }

    /// Those that can be asked.
    fn enabled(&self) -> impl Iterator<Item = &Provider> {
        let told = self.told().filter(|_| !self.is_too_old());
        let all = told.unwrap_or_default().iter();
        all.filter(|provider| provider.is_enabled)
    }

    fn label(&self, id: &str) -> String {
        let mut all = self.told().unwrap_or_default().iter().rev();
        let label = all.find_map(|provider| {
            let label = provider
                .label
                .as_deref()
                .filter(|label| !label.is_empty())?;
            (provider.id == id).then_some(label)
        });
        label.unwrap_or(id).into()
    }

    fn question(&self, provider: &str) -> Question {
        Question {
            folder: self.paging.folder.clone(),
            text: self.paging.text.clone(),
            limit: self.paging.limit,
            provider: provider.into(),
        }
    }

    fn questions(&self) -> Vec<Question> {
        let enabled = self.enabled();
        enabled
            .map(|provider| self.question(&provider.id))
            .collect()
    }

    const fn can_ask(&self) -> bool {
        self.is_open && self.target.is_connected
    }

    /// What to ask now, each time once.
    pub fn ask(&mut self) -> Vec<(Question, Attempt)> {
        let questions = match self.can_ask() {
            true => self.questions(),
            false => vec![],
        };
        self.listings.want(questions)
    }

    /// The user wants to see what is new.
    pub fn refresh(&mut self) -> Vec<(Question, Attempt)> {
        let folder = self.folder().map(str::to_owned);
        self.listings.outdate(folder.as_deref());
        if !self.can_ask() {
            return vec![];
        }
        let questions = self.questions().into_iter();
        questions.map(|one| self.listings.ask(one)).collect()
    }

    /// Asks one of them again.
    pub fn retry(&mut self, provider: &str) -> Option<(Question, Attempt)> {
        let question = self.question(provider);
        self.can_ask().then(|| self.listings.ask(question))
    }

    pub fn answer(&mut self, question: &Question, attempt: Attempt, answer: Result<Found, String>) {
        self.listings.answer(question, attempt, answer);
    }

    /// Those of all providers, the latest first.
    fn sessions<'a>(&'a self, known: &[Known<'a>]) -> Vec<&'a Session> {
        let found = known.iter().filter_map(|known| known.found);
        let mut sessions: Vec<&Session> = vec![];
        let mut keys = std::collections::HashSet::new();
        for session in found.flat_map(|found| &found.sessions) {
            if keys.insert(&session.key) {
                sessions.push(session);
            }
        }
        sessions.sort_by_key(|session| std::cmp::Reverse(session.last_activity));
        sessions
    }

    pub const fn is_importing(&self) -> bool {
        matches!(self.stage, Stage::Running(..))
    }

    /// Begins with it, unless another one is on its way.
    pub fn import(&mut self, key: &SessionKey) -> Option<Wish> {
        if self.is_importing() {
            return None;
        }
        if !self.target.is_connected {
            self.stage = Stage::Failed;
            return None;
        }
        let questions = self.questions();
        let known: Vec<_> = questions
            .iter()
            .map(|one| self.listings.known(one))
            .collect();
        let sessions = self.sessions(&known);
        let session = sessions.into_iter().find(|session| session.key == *key)?;
        if session.folder.is_empty() {
            self.stage = Stage::Failed;
            return None;
        }
        // A list for one folder has only what the daemon found to be in it. It can follow links,
        // which this app can't.
        let own = self.scope().filter(|scope| {
            !scope.workspace.is_empty()
                && !scope.folder.is_empty()
                && (self.folder().is_some() || is_same(&session.folder, &scope.folder))
        });
        let home = match own {
            Some(scope) => Home::Workspace(scope.workspace.clone()),
            None if self.goal == Goal::Begin => Home::New,
            None => Home::OfFolder,
        };
        let wish = Wish {
            session: key.clone(),
            folder: session.folder.clone(),
            home,
        };
        let folder = self.folder().map(Into::into);
        self.stage = Stage::Running(key.clone(), folder);
        Some(wish)
    }

    /// The session is an agent now.
    pub fn imported(&mut self) {
        if let Stage::Running(_, folder) = std::mem::take(&mut self.stage) {
            self.listings.outdate(folder.as_deref());
        }
    }

    pub fn fail(&mut self) {
        self.stage = Stage::Failed;
    }

    pub fn page(&self) -> Page {
        let (told, is_too_old) = (self.told(), self.is_too_old());
        let questions = self.questions();
        let known: Vec<_> = questions
            .iter()
            .map(|one| self.listings.known(one))
            .collect();
        let has_asked = !known.is_empty();
        let is_loading =
            self.target.can.lists && told.is_none() || known.iter().any(|known| known.is_pending);

        let all = self.sessions(&known);
        let is_any = |session: &&Session| {
            let chosen = self.provider.as_ref();
            chosen.is_none_or(|chosen| session.key.provider == *chosen)
        };
        let count = all.len();
        let sessions = all.into_iter().filter(is_any);
        let rows: Vec<_> = sessions.map(|session| self.row(session)).collect();

        let notices = if !self.target.is_connected {
            vec![Notice::NotConnected]
        } else if is_too_old {
            vec![Notice::TooOld]
        } else {
            let all = [
                (told.is_some() && !has_asked, Notice::NoProviders),
                (is_loading && rows.is_empty(), Notice::Loading),
                (self.stage == Stage::Failed, Notice::NotImported),
            ];
            let said = all.into_iter().filter(|(is_so, _)| *is_so);
            said.map(|(_, notice)| notice).collect()
        };
        let has_failed = known.iter().all(|known| known.failure.is_some());
        let is_empty = has_asked && !is_loading && !has_failed && rows.is_empty();
        let imported = known.iter().filter_map(|known| known.found);
        let imported = imported.map(|found| found.already_imported).sum();
        Page {
            is_scoped: self.folder().is_some(),
            notices,
            problems: self.problems(&questions, &known),
            choices: self.choices(),
            is_busy: self.is_importing(),
            has_more: self.has_more(&known),
            is_refreshing: known.iter().any(|known| known.is_running),
            empty: is_empty.then(|| self.why_empty(count, imported)),
            rows,
        }
    }

    fn row(&self, session: &Session) -> Row {
        let some = |text: &Option<String>| {
            let text = text.as_deref().map(str::trim);
            text.filter(|text| !text.is_empty()).map(str::to_owned)
        };
        let first = || some(&session.first_prompt);
        let title = some(&session.title).or_else(first);
        let preview = some(&session.last_prompt).or_else(first);
        Row {
            title: title.unwrap_or_else(|| "Untitled session".into()),
            preview: preview.unwrap_or_else(|| "No prompt preview".into()),
            folder: Some(describe(&session.folder, &self.projects))
                .filter(|folder| self.folder().is_none() && !folder.is_empty()),
            last_activity: session.last_activity,
            is_importing: matches!(&self.stage, Stage::Running(key, _) if *key == session.key),
            key: session.key.clone(),
        }
    }

    fn problems(&self, questions: &[Question], known: &[Known<'_>]) -> Vec<Problem> {
        let all = questions.iter().zip(known);
        let problem = |(question, known): (&Question, &Known<'_>)| {
            let told = known.found.and_then(|found| found.problem.as_deref());
            let why = known.failure.or(told)?.trim();
            Some(Problem {
                provider: question.provider.clone(),
                label: self.label(&question.provider),
                why: (!why.is_empty()).then(|| why.into()),
                is_running: known.is_running,
            })
        };
        all.filter_map(problem).collect()
    }

    fn choices(&self) -> Vec<Choice> {
        let mut ids: Vec<_> = self.enabled().map(|provider| &*provider.id).collect();
        ids.sort_by(|one, other| one.encode_utf16().cmp(other.encode_utf16()));
        let choice = |id: &str| Choice {
            provider: id.into(),
            label: self.label(id),
        };
        ids.into_iter().map(choice).collect()
    }

    /// A provider that filled its page may have more. While a longer page comes, the button stays.
    fn has_more(&self, known: &[Known<'_>]) -> bool {
        let limit = self.paging.limit;
        next_page(limit) != limit
            && known.iter().any(|known| {
                let count = known.found.map_or(0, |found| found.sessions.len());
                count > 0 && (known.is_shorter || count >= limit as usize)
            })
    }

    /// `count` is how many there are of all providers.
    fn why_empty(&self, count: usize, already_imported: u64) -> String {
        if !self.text().is_empty() {
            return "No sessions match your search.".into();
        }
        if let Some(provider) = self.provider.as_ref().filter(|_| count > 0) {
            return format!("No {} sessions found.", self.label(provider));
        }
        match already_imported {
            0 => "No recent sessions to import.".into(),
            _ => "All recent sessions are already imported.".into(),
        }
    }
}

impl Default for Importing {
    fn default() -> Self {
        Self::new()
    }
}
