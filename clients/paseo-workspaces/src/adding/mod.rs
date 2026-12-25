//! Adding a project: a folder that is there, a clone of a repository, or a new folder.
//!
//! [`Adding`] is what the user has chosen and typed so far. [`Adding::page`] tells what to show of
//! it, together with what the daemons found.

mod folders;
mod remote;
mod search;

use std::ops::Not;

pub use self::folders::{Folder, locations, short};
pub use self::search::{Answer, Findings, Question, Search};
use crate::key::HostId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Existing,
    Clone,
    NewFolder,
}

impl Way {
    pub const ALL: [Self; 3] = [Self::Existing, Self::Clone, Self::NewFolder];
}

/// What a daemon can do for a new project.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Abilities {
    pub adds: bool,
    /// The app can show the system's window for folders, because the daemon is on this machine.
    pub browses: bool,
    pub clones: bool,
    pub searches_repositories: bool,
    pub creates_folders: bool,
}

/// A daemon that a project can go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub id: HostId,
    pub name: String,
    pub is_online: bool,
    pub can: Abilities,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Https,
    Ssh,
}

impl Protocol {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Https => "HTTPS",
            Self::Ssh => "SSH",
        }
    }
}

/// A repository to clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub id: String,
    /// Mostly with its owner.
    pub name: String,
    /// Or `owner/name`, which needs a protocol.
    pub address: String,
    pub protocol: Option<Protocol>,
    pub about: Option<String>,
    /// The user typed it.
    is_typed: bool,
}

impl Repository {
    /// One that a daemon found.
    pub fn found(id: String, name: String, address: String, about: Option<String>) -> Self {
        Self {
            // Of one that the user typed, the original recognizes the ID.
            is_typed: id.starts_with("manual:"),
            id,
            name,
            address,
            protocol: None,
            about,
        }
    }

    /// What the user may mean if they do not search.
    fn typed(text: &str) -> Vec<Self> {
        let text = text.trim();
        if let Some(name) = remote::name(text) {
            return vec![Self {
                id: format!("manual:{text}"),
                name,
                address: text.to_owned(),
                protocol: None,
                about: Some("Clone this repository URL".into()),
                is_typed: true,
            }];
        }
        let mut parts = text.split('/');
        let is_part = |part: Option<&str>| {
            part.is_some_and(|part| !part.is_empty() && !part.contains(char::is_whitespace))
        };
        let is_short = is_part(parts.next()) && is_part(parts.next()) && parts.next().is_none();
        if !is_short {
            return vec![];
        }
        let both = [Protocol::Https, Protocol::Ssh].map(|protocol| Self {
            id: format!("manual:{}:{text}", protocol.name().to_lowercase()),
            name: text.to_owned(),
            address: text.to_owned(),
            protocol: Some(protocol),
            about: Some(format!("Clone owner/repo via {}", protocol.name())),
            is_typed: true,
        });
        both.into()
    }

    /// The one that the text names comes first.
    fn matching(found: &[Self], text: &str) -> Vec<Self> {
        let named = text.trim().to_lowercase();
        let is_named = |repository: &&Self| {
            repository.name.to_lowercase() == named || repository.address.to_lowercase() == named
        };
        let (mut first, others): (Vec<_>, Vec<_>) = found.iter().partition::<Vec<_>, _>(is_named);
        let typed = if first.is_empty() {
            Self::typed(text)
        } else {
            vec![]
        };
        first.extend(&typed);
        first.into_iter().chain(others).cloned().collect()
    }

    /// The name of the folder that a clone makes.
    fn folder(&self) -> &str {
        let name = folders::name(&self.name);
        name.strip_suffix(".git").unwrap_or(name)
    }
}

/// What to ask a daemon to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    Open {
        path: String,
    },
    Clone {
        address: String,
        protocol: Option<Protocol>,
        location: String,
    },
    Create {
        name: String,
        location: String,
    },
}

impl Wish {
    /// Where the next project may go too, once this has worked.
    pub fn location(&self) -> Option<&str> {
        match self {
            Self::Open { .. } => None,
            Self::Clone { location, .. } | Self::Create { location, .. } => Some(location),
        }
    }

    /// What to say if it fails and nobody knows why.
    pub const fn failed(&self) -> &'static str {
        match self {
            Self::Open { .. } => "Unable to add project",
            Self::Clone { .. } => "Unable to clone project",
            Self::Create { .. } => "Unable to create folder",
        }
    }
}

/// A wish that is carried out. Only the latest one counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt(u64);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    Choosing,
    Running,
    /// Why it did not work.
    Failed(String),
}

/// What is known of the daemon that the project goes to, besides what it can do.
#[derive(Debug, Clone, Copy)]
pub struct Known<'a> {
    /// The folders of the projects of its workspaces.
    pub projects: &'a [String],
    /// Where the last new project went.
    pub last_location: Option<&'a str>,
}

/// What the user chose and typed, for one of the lists.
#[derive(Debug, Clone, Default)]
struct List {
    text: String,
    /// The ID of a row. It stays the same row if a new answer moves it.
    picked: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Adding {
    targets: Vec<Target>,
    target: Option<HostId>,
    way: Way,
    existing: List,
    clone: List,
    clone_location: Option<String>,
    name: String,
    folder_location: Option<String>,
    stage: Stage,
    attempts: u64,
    pub folders: Search<String>,
    pub repositories: Search<Repository>,
}

/// One of the things to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub about: Option<String>,
}

/// What to say instead of rows, or above them if it is a problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    Pending,
    Empty(&'static str),
    Problem(String),
}

/// What to show of one of the ways.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub rows: Vec<Row>,
    pub active: Option<usize>,
    pub notice: Option<Notice>,
    /// Why the daemon can't do this.
    pub unavailable: Option<&'static str>,
    /// The folder that the new one goes into, and where it will be.
    pub location: Option<(String, String)>,
    pub wrong_name: Option<&'static str>,
    pub button: &'static str,
    /// `None` until there is something to do.
    pub wish: Option<Wish>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Next,
    Previous,
}

/// What to search for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    Folders(Question),
    Repositories(Question),
}

impl Adding {
    pub fn new(targets: Vec<Target>, preferred: Option<&HostId>) -> Self {
        Self {
            target: pick(&targets, preferred),
            targets,
            way: Way::Existing,
            existing: List::default(),
            clone: List::default(),
            clone_location: None,
            name: String::new(),
            folder_location: None,
            stage: Stage::Choosing,
            attempts: 0,
            folders: Search::default(),
            repositories: Search::default(),
        }
    }

    pub const fn way(&self) -> Way {
        self.way
    }

    /// `None` if there is no daemon that a project could go to.
    pub fn target(&self) -> Option<&Target> {
        let chosen = self.target.as_ref()?;
        self.targets.iter().find(|target| target.id == *chosen)
    }

    /// Those that the user can choose.
    pub fn targets(&self) -> impl Iterator<Item = &Target> {
        let own = self.target.as_ref();
        let targets = self.targets.iter();
        targets.filter(move |target| target.is_online || Some(&target.id) == own)
    }

    /// What is in the field of the page that is open.
    pub fn text(&self) -> &str {
        match self.way {
            Way::Existing => &self.existing.text,
            Way::Clone => &self.clone.text,
            Way::NewFolder => &self.name,
        }
    }

    pub const fn is_running(&self) -> bool {
        matches!(self.stage, Stage::Running)
    }

    /// Why nothing goes on.
    pub fn problem(&self) -> Option<String> {
        if let Stage::Failed(why) = &self.stage {
            return Some(why.clone());
        }
        let offline = self.target().filter(|target| !target.is_online)?;
        Some(format!("{} is offline", offline.name))
    }

    /// The one that was chosen stays so while it is away, with all that was typed. Otherwise that
    /// would go to another machine.
    pub fn set_targets(&mut self, targets: Vec<Target>) {
        self.targets = targets;
        if self.target().is_none() {
            self.go_to(pick(&self.targets, None));
        }
    }

    fn go_to(&mut self, target: Option<HostId>) {
        self.target = target;
        self.existing.picked = None;
        self.clone.picked = None;
        self.clone_location = None;
        self.folder_location = None;
        self.stage = Stage::Choosing;
    }

    pub fn choose_target(&mut self, id: &HostId) {
        let is_other = self.target.as_ref() != Some(id);
        let mut online = self.targets.iter().filter(|target| target.is_online);
        if is_other && !self.is_running() && online.any(|target| target.id == *id) {
            self.go_to(Some(id.clone()));
        }
    }

    pub fn choose_way(&mut self, way: Way) {
        if way != self.way && !self.is_running() {
            self.way = way;
            self.stage = Stage::Choosing;
        }
    }

    /// The user changed the text in the field.
    pub fn set_text(&mut self, text: &str) {
        let list = match self.way {
            Way::Existing => &mut self.existing,
            Way::Clone => &mut self.clone,
            Way::NewFolder => {
                text.clone_into(&mut self.name);
                self.stage = Stage::Choosing;
                return;
            }
        };
        text.clone_into(&mut list.text);
        list.picked = None;
        self.stage = Stage::Choosing;
    }

    pub fn set_location(&mut self, location: &str) {
        match self.way {
            Way::Existing => return,
            Way::Clone => self.clone_location = Some(location.to_owned()),
            Way::NewFolder => self.folder_location = Some(location.to_owned()),
        }
        self.stage = Stage::Choosing;
    }

    pub fn pick(&mut self, row: &str) {
        let list = match self.way {
            _ if self.is_running() => return,
            Way::Existing => &mut self.existing,
            Way::Clone => &mut self.clone,
            Way::NewFolder => return,
        };
        list.picked = Some(row.to_owned());
        self.stage = Stage::Choosing;
    }

    /// Picks the row below or above, and goes around at the ends. False if there is none.
    pub fn step(&mut self, step: Step, known: Known<'_>) -> bool {
        let Page { rows, active, .. } = self.page(known);
        let Some(last) = rows.len().checked_sub(1) else {
            return false;
        };
        let to = match (step, active) {
            (Step::Next, None) => 0,
            (Step::Next, Some(at)) if at == last => 0,
            (Step::Next, Some(at)) => at + 1,
            (Step::Previous, None | Some(0)) => last,
            (Step::Previous, Some(at)) => at - 1,
        };
        self.pick(&rows[to].id);
        true
    }

    /// The user stopped typing for a moment.
    pub fn pause(&mut self) {
        self.folders.pause(&self.existing.text);
        self.repositories.pause(&self.clone.text);
    }

    /// What to search for, each time once.
    pub fn search(&mut self) -> Option<Wanted> {
        let target = self.target().filter(|target| target.is_online)?;
        let (id, can) = (target.id.clone(), target.can);
        match self.way {
            // A daemon finds nothing for no text.
            Way::Existing if can.adds && !self.existing.text.trim().is_empty() => {
                self.folders.ask(&id).map(Wanted::Folders)
            }
            Way::Clone if can.clones && can.searches_repositories => {
                self.repositories.ask(&id).map(Wanted::Repositories)
            }
            _ => None,
        }
    }

    /// The wish to carry out, if there is one and none is carried out already.
    pub fn submit(&mut self, known: Known<'_>) -> Option<(Attempt, Wish)> {
        if self.is_running() {
            return None;
        }
        let wish = self.page(known).wish?;
        Some((self.begin(), wish))
    }

    /// The user chose a folder in the system's window.
    pub fn open(&mut self, path: String) -> Option<(Attempt, Wish)> {
        let can_open = !self.is_running() && self.target.is_some();
        can_open.then(|| (self.begin(), Wish::Open { path }))
    }

    fn begin(&mut self) -> Attempt {
        self.attempts += 1;
        self.stage = Stage::Running;
        Attempt(self.attempts)
    }

    /// Whether anybody still waits for this.
    pub fn is_current(&self, attempt: Attempt) -> bool {
        self.is_running() && attempt.0 == self.attempts
    }

    pub fn fail(&mut self, attempt: Attempt, why: String) {
        if self.is_current(attempt) {
            self.stage = Stage::Failed(why);
        }
    }

    /// Something went wrong before there was a wish.
    pub fn refuse(&mut self, why: &str) {
        if !self.is_running() {
            self.stage = Stage::Failed(why.to_owned());
        }
    }

    pub fn page(&self, known: Known<'_>) -> Page {
        let target = self.target();
        let can = target.map(|target| target.can).unwrap_or_default();
        let host = target.filter(|target| target.is_online);
        let host = host.map(|target| &target.id);
        let mut page = match self.way {
            Way::Existing => self.existing_page(host, can, known),
            Way::Clone => self.clone_page(host, can, known),
            Way::NewFolder => self.folder_page(can, known),
        };
        if host.is_none() {
            page.wish = None;
        }
        page
    }

    fn existing_page(&self, host: Option<&HostId>, can: Abilities, known: Known<'_>) -> Page {
        let List { text, picked } = &self.existing;
        let is_blank = text.trim().is_empty();
        let search = host.filter(|_| can.adds && !is_blank).map(|host| {
            let failed = "Unable to search folders";
            self.folders.findings(host, text, failed)
        });
        let search = search.unwrap_or(Findings::NOTHING);
        let folders = match can.adds {
            true => {
                let projects = known.projects.iter().map(String::as_str);
                folders::matching(projects, search.found, text)
            }
            false => vec![],
        };
        let is_typed = folders.first().is_some_and(|folder| folder.is_typed);
        let rows = folders.into_iter().map(|Folder { path, is_typed }| {
            let short = short(&path);
            let (title, about) = match is_typed {
                true => (short, "Open this path".into()),
                false => (folders::name(&path).to_owned(), short),
            };
            Row {
                id: path,
                title,
                about: Some(about),
            }
        });
        let rows: Vec<_> = rows.collect();
        let active = active(&rows, picked.as_deref(), search.is_pending && !is_typed);
        let unavailable = can.adds.not().then_some("Update the host to add projects");
        let empty = if is_blank {
            "No folders yet"
        } else {
            "No matching folders"
        };
        Page {
            wish: active.map(|at| Wish::Open {
                path: rows[at].id.clone(),
            }),
            notice: Some(notice(unavailable, &search, empty)),
            rows,
            active,
            unavailable,
            location: None,
            wrong_name: None,
            button: "Open project",
        }
    }

    fn clone_page(&self, host: Option<&HostId>, can: Abilities, known: Known<'_>) -> Page {
        let List { text, picked } = &self.clone;
        let does_search = can.clones && can.searches_repositories;
        let search = host.filter(|_| does_search).map(|host| {
            let failed = "Unable to search GitHub";
            self.repositories.findings(host, text, failed)
        });
        let search = search.unwrap_or(Findings::NOTHING);
        let all = match can.clones {
            true => Repository::matching(search.found, text),
            false => vec![],
        };
        let rows = all.iter().map(|repository| Row {
            id: repository.id.clone(),
            title: match repository.protocol {
                Some(protocol) => format!("{} via {}", repository.name, protocol.name()),
                None => repository.name.clone(),
            },
            about: repository.about.clone(),
        });
        let rows: Vec<_> = rows.collect();
        let is_typed = all.first().is_some_and(|repository| repository.is_typed);
        let active = active(&rows, picked.as_deref(), search.is_pending && !is_typed);
        let unavailable = (!can.clones).then_some("Update the host to clone projects");
        let empty = match (can.searches_repositories, text.trim()) {
            (false, _) => "Paste a Git URL or owner/repo",
            (true, "") => "Search GitHub or paste a Git URL",
            (true, _) => "No matching projects",
        };
        let location = self.location(self.clone_location.as_ref(), known);
        let repository = active.map(|at| &all[at]);
        let goal = match repository {
            Some(repository) => folders::join(&location, repository.folder()),
            None => location.clone(),
        };
        Page {
            wish: repository.map(|repository| Wish::Clone {
                address: repository.address.clone(),
                protocol: repository.protocol,
                location: location.clone(),
            }),
            notice: Some(notice(unavailable, &search, empty)),
            rows,
            active,
            unavailable,
            location: Some((location, goal)),
            wrong_name: None,
            button: "Clone project",
        }
    }

    fn folder_page(&self, can: Abilities, known: Known<'_>) -> Page {
        let name = Some(self.name.trim()).filter(|name| !name.is_empty());
        let wrong_name = name.and_then(folders::why_not);
        // Of another one, nobody may believe that it leads out of the location.
        let name = name.filter(|_| wrong_name.is_none());
        let location = self.location(self.folder_location.as_ref(), known);
        let goal = match name {
            Some(name) => folders::join(&location, name),
            None => location.clone(),
        };
        Page {
            wish: name
                .filter(|_| can.creates_folders)
                .map(|name| Wish::Create {
                    name: name.to_owned(),
                    location: location.clone(),
                }),
            rows: vec![],
            active: None,
            notice: None,
            unavailable: (!can.creates_folders).then_some("Update the host to create folders"),
            location: Some((location, goal)),
            wrong_name,
            button: "Create project",
        }
    }

    fn location(&self, chosen: Option<&String>, known: Known<'_>) -> String {
        let usual = || folders::default_location(known.last_location, known.projects);
        chosen.cloned().unwrap_or_else(usual)
    }
}

fn pick(targets: &[Target], preferred: Option<&HostId>) -> Option<HostId> {
    let mut online = targets.iter().filter(|target| target.is_online);
    let first = online.clone().next();
    let wanted = online.find(|target| Some(&target.id) == preferred);
    wanted.or(first).map(|target| target.id.clone())
}

/// The first row, unless the user picked one. Rows for an earlier text wait for the new ones. If
/// the one that was picked is gone, it is up to the user to pick another one.
fn active(rows: &[Row], picked: Option<&str>, waits: bool) -> Option<usize> {
    match picked {
        Some(picked) => rows.iter().position(|row| row.id == picked),
        None => (!waits && !rows.is_empty()).then_some(0),
    }
}

fn notice<T>(
    unavailable: Option<&'static str>,
    search: &Findings<'_, T>,
    empty: &'static str,
) -> Notice {
    match (unavailable, search.problem) {
        (Some(why), _) => Notice::Empty(why),
        (None, Some(problem)) => Notice::Problem(problem.to_owned()),
        (None, None) if search.is_pending => Notice::Pending,
        (None, None) => Notice::Empty(empty),
    }
}
