//! Plays random stories of the page for a new workspace, which have to offer and choose the same as
//! the original app.
//!
//! `clients/compare/record-new-workspaces.mjs` made them.

use paseo_client::checkouts::Git;
use paseo_client::references::Found;
use paseo_protocol::{
    BranchSuggestionsResponsePayloadBranchDetailsItem as Detail, CheckoutWorktree,
    WorkspaceProjectDescriptorPayload,
};
use paseo_workspaces::new_workspace::{
    Action, Around, At, Base, Bases, Candidate, Candidates, Choice, Choosing, Isolation, Kind,
    Offer, Place, Setup, Wish, existing, source, usual_base, without_home,
};
use paseo_workspaces::{Abilities, Activities, Host, HostId, Told};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    start: Start,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Start {
    adds_workspaces: bool,
    has_no_project: bool,
    chooses_action: bool,
    wants_no_project: bool,
    route: Option<Route>,
    last: Option<String>,
    usual: Option<String>,
    is_fork: bool,
    #[serde(flatten)]
    known: Known,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Route {
    project_id: String,
    source_directory: String,
    display_name: String,
}

/// What the daemon has told.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Known {
    projects: Vec<WorkspaceProjectDescriptorPayload>,
    is_complete: bool,
    worktrees: Vec<CheckoutWorktree>,
    branches: Vec<Detail>,
    changes: Vec<Found>,
    checkout: Checkout,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Checkout {
    current_branch: Option<String>,
    #[serde(default, with = "told")]
    upstream_ref: Option<Option<String>>,
    #[serde(default, with = "told")]
    default_base_ref: Option<Option<String>>,
}

impl Checkout {
    fn git(&self) -> Git {
        Git {
            branch: self.current_branch.clone(),
            upstream: self.upstream_ref.clone(),
            default_base: self.default_base_ref.clone(),
            root: "/repos/p1".into(),
            main_root: None,
            is_paseo_worktree: false,
            is_dirty: false,
            base: None,
            base_branch: None,
            comparison_base: None,
            ahead_behind: None,
            upstream_state: None,
            ahead_of_upstream: None,
            behind_upstream: None,
            pull_remote: None,
            push_remote: None,
            first_push_remote: None,
            path_in_root: None,
            remote_url: None,
        }
    }
}

mod told {
    use serde::{Deserialize, Deserializer};

    pub fn deserialize<'a, D: Deserializer<'a>>(
        from: D,
    ) -> Result<Option<Option<String>>, D::Error> {
        Option::deserialize(from).map(Some)
    }
}

#[derive(Deserialize)]
struct Step {
    sees: Value,
    told: Option<serde_json::Map<String, Value>>,
    project: Option<String>,
    isolation: Option<String>,
    existing: Option<String>,
    action: Option<(String, String)>,
    base: Option<String>,
    #[serde(default)]
    pasted: bool,
    found: Option<Found>,
}

fn isolation(name: &str) -> Isolation {
    match name {
        "local" => Isolation::Local,
        "worktree" => Isolation::Worktree,
        _ => panic!("no isolation: {name}"),
    }
}

fn kind(name: &str) -> Kind {
    if name == "branch" {
        Kind::Branch
    } else {
        Kind::Change
    }
}

fn action(name: &str) -> Action {
    if name == "checkout" {
        Action::CheckOut
    } else {
        Action::BranchOff
    }
}

fn option_id(base: &Base) -> String {
    match base {
        Base::Branch(branch) => format!("branch:{}", branch.reference),
        Base::Change(change) => format!("github-pr:{}", change.number),
    }
}

fn project_id(project: &Candidate) -> String {
    format!("project:{}", project.key.0)
}

struct Page {
    host: HostId,
    start: Start,
    all: Candidates,
    choosing: Choosing,
    choice: Choice,
    setup: Setup,
}

impl Page {
    fn new(start: Start) -> Self {
        let host = HostId("srv".into());
        let project = start.route.as_ref().map(|route| {
            let (id, name) = (&route.project_id, &route.display_name);
            Candidate::untold(&host.0, id, name, &route.source_directory)
        });
        let mut page = Self {
            host,
            choosing: Choosing::new(Wish {
                project,
                no_project: start.wants_no_project,
            }),
            start,
            all: Candidates::default(),
            choice: Choice::Nothing,
            setup: Setup::default(),
        };
        page.settle();
        page
    }

    fn settle(&mut self) {
        let host = Host {
            id: &self.host,
            name: "",
            archiving: &std::collections::BTreeSet::new(),
            removing: &std::collections::BTreeSet::new(),
            labels: &paseo_workspaces::Catalog::default(),
            told: Some(Told {
                projects: self.start.known.projects.iter().collect(),
                workspaces: vec![],
            }),
            activities: &Activities::default(),
            is_connected: true,
            has_times: true,
            adds_workspaces: self.start.adds_workspaces,
            adds_loose_workspaces: self.start.has_no_project,
            can: Abilities::default(),
        };
        self.all = Candidates::of(&host);
        let offer = offer(&self.all, &self.start);
        self.choosing.follow(offer, self.start.last.as_deref());
        self.choice = self.choosing.choice(offer);
        self.setup.follow(&self.choice);
    }

    fn around(&self) -> Around<'_> {
        around(&self.choice, &self.start)
    }

    fn usual_base(&self) -> Option<Base> {
        usual_base(&self.start.known.checkout.git(), self.start.is_fork)
    }

    fn bases(&self) -> Bases {
        let known = &self.start.known;
        let chosen = self.setup.base().cloned().or_else(|| self.usual_base());
        Bases::new(&known.branches, &known.changes, chosen)
    }

    fn act(&mut self, step: &Step) {
        if let Some(told) = &step.told {
            self.hear(told);
        }
        if let Some(id) = &step.project {
            self.pick_project(id);
        }
        if let Some(name) = &step.isolation {
            self.setup.choose_isolation(isolation(name));
        }
        if let Some(path) = &step.existing {
            self.setup.choose_existing(path.clone());
        }
        if let Some((of, what)) = &step.action {
            self.setup.choose_action(kind(of), action(what));
        }
        if let Some(id) = &step.base {
            let bases = self.bases();
            let lists =
                [Kind::Branch, Kind::Change].map(|kind| bases.list(kind, Action::BranchOff));
            let mut all = lists.iter().flatten().filter_map(|(id, _)| bases.get(id));
            let base = all.find(|base| option_id(base) == *id).unwrap();
            let around = around(&self.choice, &self.start);
            self.setup.choose_base(base.clone(), around);
        }
        if step.pasted {
            self.setup.expect_change();
        }
        if let Some(change) = &step.found {
            self.setup.found_change(change.clone());
        }
        self.settle();
    }

    fn hear(&mut self, told: &serde_json::Map<String, Value>) {
        let known = &mut self.start.known;
        for (name, value) in told.clone() {
            match &*name {
                "projects" => known.projects = serde_json::from_value(value).unwrap(),
                "isComplete" => known.is_complete = value == true,
                "worktrees" => known.worktrees = serde_json::from_value(value).unwrap(),
                "branches" => known.branches = serde_json::from_value(value).unwrap(),
                "changes" => known.changes = serde_json::from_value(value).unwrap(),
                "checkout" => known.checkout = serde_json::from_value(value).unwrap(),
                _ => panic!("nobody tells {name}"),
            }
        }
    }

    fn pick_project(&mut self, id: &str) {
        let is_other = self.chosen() != id;
        let offer = offer(&self.all, &self.start);
        match self.all.all.iter().find(|own| project_id(own) == id) {
            Some(project) => self.choosing.pick(project),
            None => {
                let last = self.start.last.as_deref();
                self.choosing.pick_no_project(offer, last);
            }
        }
        if is_other {
            self.setup.forget_base();
        }
    }

    fn chosen(&self) -> String {
        match &self.choice {
            Choice::Project(project) => project_id(project),
            Choice::NoProject => "no-project".into(),
            Choice::Nothing => String::new(),
            Choice::Gone(_) => unreachable!("there is one daemon"),
        }
    }

    fn place(&self) -> Place {
        let usual = self.start.usual.as_deref().map(isolation);
        self.setup.place(usual, self.around())
    }

    fn source(&self) -> Value {
        let project = match &self.choice {
            Choice::Nothing => return Value::Null,
            Choice::NoProject => return json!({ "kind": "managed_directory" }),
            Choice::Project(project) => project,
            Choice::Gone(_) => unreachable!("there is one daemon"),
        };
        let at = match self.place() {
            Place::Local => At::Folder(project.folder.clone()),
            Place::Existing(path) => At::Folder(path),
            Place::NewWorktree => {
                let usual = self.usual_base();
                match self.setup.checkout(usual.as_ref(), self.around()) {
                    Ok(checkout) => At::Worktree {
                        name: "slug".into(),
                        checkout,
                    },
                    Err(held) => {
                        let (branch, path) = (&held.branch, &held.path);
                        let is_project = held.is_project;
                        let own =
                            json!({ "branch": branch, "path": path, "isProject": is_project });
                        return json!({ "held": own });
                    }
                }
            }
        };
        serde_json::to_value(source(at, project)).unwrap()
    }

    fn sees(&self) -> Value {
        let bases = self.bases();
        let list = |kind, action| -> Value {
            let rows = bases.list(kind, action).into_iter();
            rows.map(|(id, label)| json!([option_id(bases.get(&id).unwrap()), label]))
                .collect()
        };
        let branches = bases.list(Kind::Branch, Action::BranchOff);
        let branches = branches.iter().filter_map(|(id, _)| bases.get(id));
        let mut spoken: Vec<_> = branches
            .filter_map(|base| match base {
                Base::Branch(branch) => Some((branch.spoken.clone(), branch.distance.clone())),
                Base::Change(_) => None,
            })
            .collect();
        spoken.sort_by_key(|(spoken, distance)| {
            format!("{spoken},{}", distance.as_deref().unwrap_or(""))
        });
        let mut projects: Vec<_> = self.all.all.iter().map(|own| own.name.as_str()).collect();
        if self.start.has_no_project {
            projects.insert(0, "No project");
        }
        let existing = existing(self.around().worktrees);
        let existing = existing.iter().map(|own| json!([own.path, own.name]));
        json!({
            "choice": self.chosen(),
            "projects": projects,
            "existing": existing.collect::<Vec<_>>(),
            "place": match self.place() {
                Place::Local => "local".into(),
                Place::NewWorktree => "worktree".into(),
                Place::Existing(path) => path,
            },
            "bases": {
                "chosen": bases.chosen().map(Base::label),
                "off": list(Kind::Branch, Action::BranchOff),
                "work": list(Kind::Branch, Action::CheckOut),
                "changes": list(Kind::Change, Action::CheckOut),
                "spoken": spoken,
            },
            "source": self.source(),
        })
    }
}

fn offer<'a>(projects: &'a Candidates, start: &Start) -> Offer<'a> {
    Offer {
        projects,
        is_complete: start.known.is_complete,
        has_no_project: start.has_no_project,
    }
}

fn around<'a>(choice: &Choice, start: &'a Start) -> Around<'a> {
    let Choice::Project(project) = choice else {
        return Around::default();
    };
    Around {
        worktrees: &start.known.worktrees,
        makes_worktrees: start.adds_workspaces && project.is_git,
        chooses_action: start.chooses_action,
    }
}

#[test]
fn it_offers_and_chooses_what_the_original_does() {
    let stories = include_str!("original-new-workspaces.jsonl").lines();
    for (at, story) in stories.enumerate() {
        let story: Story = serde_json::from_str(story).unwrap();
        let mut page = Page::new(story.start);
        for (count, step) in story.steps.iter().enumerate() {
            page.act(step);
            let sees = page.sees();
            for (part, original) in step.sees.as_object().unwrap() {
                assert_eq!(
                    sees[part], *original,
                    "{part} in step {count} of story {at}"
                );
            }
        }
    }
}

#[test]
fn a_path_at_home_is_short() {
    assert_eq!(without_home("/Users/me/trees/one"), "~/trees/one");
    assert_eq!(without_home("/home/me"), "~");
    assert_eq!(without_home("/srv/trees/one"), "/srv/trees/one");
}
