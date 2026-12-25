//! Uses what is around the changes: the branch, its base, its change request and its commits.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Entity, Pixels, Size, px, size};
use paseo_changes::{Checkout, Commit, Commits, Diff, Git};
use paseo_changes_view::{
    BranchEvent, Layout, Panel, PanelEvent, Shows, Status, Told,
    names::{self, commit},
};
use paseo_content::diff::{Body, Change, File};
use paseo_git_actions::{Forge, Hosting, Mergeable, Request, RequestState, SignIn};
use paseo_ui::content::Choices;
use paseo_ui::driver::Driver;
use paseo_ui::file_menu::Offers;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use paseo_ui::tree::pressed;

struct Person {
    driver: Driver,
    panel: Entity<Panel>,
    heard: Rc<RefCell<Vec<PanelEvent>>>,
}

fn told() -> Told {
    let git = Git {
        branch: Some("feature".into()),
        base: Some("refs/remotes/origin/main".into()),
        is_own_worktree: true,
        has_remote: true,
        ..Git::default()
    };
    Told {
        status: Status::Known(Checkout {
            git: Some(git),
            error: None,
        }),
        sets_base: true,
        ..Told::default()
    }
}

fn commits(count: usize) -> Commits {
    let commit = |at| Commit {
        sha: format!("{at}abcdef"),
        short_sha: format!("{at}abc"),
        subject: "Change it".into(),
        written: "2026-01-01T00:00:00Z".into(),
        is_on_remote: false,
    };
    Commits::Known {
        base: Some("main".into()),
        commits: (0..count).map(commit).collect(),
    }
}

fn branch(name: &Name, index: usize) -> Name {
    Name::of(name.as_str(), format!("option-{index}"))
}

impl Person {
    fn sees(told: Told) -> Self {
        Self::sees_in(size(px(1000.), px(700.)), Shows::Tree, told)
    }

    fn sees_in(area: Size<Pixels>, shows: Shows, told: Told) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(vec![]));
        let (out, events) = (made.clone(), heard.clone());
        let driver = Driver::open(area, Preference::Auto, move |window, cx| {
            let look = Choices {
                ui: "Sans".into(),
                mono: "Mono".into(),
                syntax: paseo_highlight::Theme::One,
            };
            let me = cx.entity();
            let hear = move |_: &mut Panel, _, event: &PanelEvent, _: &mut Context<Panel>| {
                events.borrow_mut().push(event.clone());
            };
            cx.subscribe(&me, hear).detach();
            out.replace(Some(me));
            let mut panel = Panel::new(shows, look, Offers::default(), window, cx);
            panel.tell(told, cx);
            panel
        });
        let panel = made.take().expect("it was made");
        Self {
            driver,
            panel,
            heard,
        }
    }

    fn does(&mut self, act: impl FnOnce(&mut Panel, &mut Context<Panel>)) {
        let panel = self.panel.clone();
        self.driver.update(|_, cx| panel.update(cx, act));
    }

    fn branches(&self) -> Vec<BranchEvent> {
        let heard = self.heard.take().into_iter();
        let branches = heard.filter_map(|event| match event {
            PanelEvent::Branch(event) => Some(event),
            _ => None,
        });
        branches.collect()
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn settles(&mut self) {
        self.driver.wait(Duration::from_millis(500));
    }
}

#[test]
fn it_goes_to_another_branch() {
    let mut person = Person::sees(told());
    person.driver.click(&names::BRANCH);
    assert_eq!(person.branches(), [BranchEvent::List]);
    let names = vec!["feature".into(), "main".into()];
    person.does(|panel, cx| panel.tell_branches(Ok(names), cx));
    person.settles();
    person.driver.click(&branch(&names::BRANCHES, 1));
    assert_eq!(person.branches(), [BranchEvent::Switch("main".into())]);

    // It is already there.
    person.settles();
    person.driver.click(&names::BRANCH);
    person.settles();
    person.driver.click(&branch(&names::BRANCHES, 0));
    assert_eq!(person.branches(), [BranchEvent::List]);
}

#[test]
fn without_the_branches_it_says_so() {
    let mut person = Person::sees(told());
    person.driver.click(&names::BRANCH);
    person.does(|panel, cx| panel.tell_branches(Err("no".into()), cx));
    person.settles();
    let heard = person.driver.heard(&names::BRANCHES_FAILED);
    assert!(heard.is_some());
}

#[test]
fn a_new_base_is_waited_for() {
    let mut person = Person::sees(told());
    person.driver.click(&names::BASE);
    assert_eq!(person.branches(), [BranchEvent::FindBases(String::new())]);
    let bases = || vec!["refs/heads/main".into(), "refs/remotes/origin/main".into()];
    person.does(move |panel, cx| panel.tell_bases("", Ok(bases()), cx));
    person.settles();
    person.driver.click(&branch(&names::BASES, 0));
    let set = BranchEvent::SetBase("refs/heads/main".into());
    assert_eq!(person.branches(), std::slice::from_ref(&set));

    // Meanwhile nothing else can be picked.
    person.settles();
    assert!(person.has(&names::BASE_RUNNING));
    person.driver.click(&branch(&names::BASES, 1));
    assert_eq!(person.branches(), []);

    let panel = person.panel.clone();
    let mut answer = |result| {
        person.driver.update(|window, cx| {
            panel.update(cx, |panel, cx| panel.base_was_set(result, window, cx));
        });
    };
    answer(Err("not there".into()));
    person.settles();
    assert!(person.has(&names::BASE_FAILED) && !person.has(&names::BASES_AGAIN));
    person.driver.click(&branch(&names::BASES, 0));
    assert_eq!(person.branches(), [set]);
    let panel = person.panel.clone();
    person.driver.update(|window, cx| {
        panel.update(cx, |panel, cx| panel.base_was_set(Ok(()), window, cx));
    });
    person.settles();
    assert!(!person.has(&branch(&names::BASES, 0)));
}

#[test]
fn it_looks_for_a_base_when_the_typing_stops() {
    let mut person = Person::sees(told());
    person.driver.click(&names::BASE);
    person.branches();
    person.driver.type_text("fi");
    person.driver.type_text("x");
    assert_eq!(person.branches(), []);
    person.settles();
    assert_eq!(person.branches(), [BranchEvent::FindBases("fix".into())]);

    // An answer that is late.
    person.does(|panel, cx| panel.tell_bases("", Ok(vec!["fix-old".into()]), cx));
    person.settles();
    assert!(!person.has(&branch(&names::BASES, 0)));
    person.does(|panel, cx| panel.tell_bases("fix", Err("no".into()), cx));
    person.settles();
    person.driver.click(&names::BASES_AGAIN);
    assert_eq!(person.branches(), [BranchEvent::FindBases("fix".into())]);
}

#[test]
fn only_a_worktree_shows_its_base() {
    let mut told = told();
    if let Status::Known(checkout) = &mut told.status {
        checkout.git.as_mut().expect("it is in Git").is_own_worktree = false;
    }
    let mut person = Person::sees(told);
    assert!(person.has(&names::BRANCH) && !person.has(&names::BASE));
}

#[test]
fn a_change_request_opens_here_and_in_the_browser() {
    let url = "https://github.com/a/b/pull/12";
    let request = Request {
        url: url.into(),
        state: RequestState::Open,
        is_draft: false,
        is_merged: false,
        mergeable: Mergeable::Unknown,
        merging: None,
    };
    let mut told = told();
    told.hosting.request = Some(request);
    let mut person = Person::sees(told);
    person.driver.click(&names::REQUEST);
    person.driver.click(&names::REQUEST_OUTSIDE);
    assert_eq!(
        person.branches(),
        [
            BranchEvent::ShowRequest,
            BranchEvent::OpenRequest(url.into())
        ]
    );
}

#[test]
fn it_says_what_is_missing_for_the_host() {
    let mut told = told();
    assert!(!Person::sees(told.clone()).has(&names::SETUP));
    told.hosting = Hosting {
        forge: Forge::GitLab,
        sign_in: SignIn::Missing,
        ..Hosting::default()
    };
    assert!(Person::sees(told).has(&names::SETUP));
}

#[test]
fn the_commits_open_and_are_kept_open() {
    let mut told = told();
    told.commits = commits(40);
    let mut person = Person::sees(told);
    assert!(!person.has(&commit("0abc")));
    person.driver.click(&names::COMMITS);
    let layout = Layout {
        shows_commits: true,
        ..Layout::default()
    };
    assert_eq!(person.heard.take(), [PanelEvent::Arranged(layout)]);
    person.driver.click(&commit("1abc"));
    let opened = PanelEvent::OpenCommit("1abcdef".into());
    assert_eq!(person.heard.take(), [opened]);

    // The files keep half of the room.
    let list = person.driver.find(&names::COMMIT_LIST).expect("a list");
    assert!(list.size.height < px(350.) && list.size.height > px(300.));
    assert_eq!(list.bottom(), px(700.));
}

#[test]
fn it_says_that_there_are_no_commits() {
    let mut told = told();
    told.commits = commits(0);
    let mut person = Person::sees(told.clone());
    person.driver.click(&names::COMMITS);
    assert!(person.has(&names::NO_COMMITS));

    told.commits = Commits::Failed;
    person.does(|panel, cx| panel.tell(told.clone(), cx));
    assert!(person.has(&names::COMMITS_FAILED));

    told.commits = Commits::Unsupported;
    person.does(|panel, cx| panel.tell(told, cx));
    assert!(!person.has(&names::COMMITS));
}

#[test]
fn on_a_phone_a_tree_leads_to_a_file() {
    let mut told = told();
    let file = |path: &str| {
        Arc::new(File {
            path: path.into(),
            old_path: None,
            change: Change::Modified,
            additions: 1,
            deletions: 0,
            body: Body::Binary,
        })
    };
    told.diff = Diff::Files {
        files: vec![file("src/a.rs"), file("b.rs")],
        is_too_large: false,
    };
    let mut person = Person::sees_in(size(px(390.), px(844.)), Shows::Both, told);
    let row = |index| pressed(&names::file(index));
    assert!(!person.has(&row(1)));
    person.driver.click(&names::JUMP);
    person.settles();
    // What was closed is open the next time.
    person.driver.click(&pressed(&names::folder("src")));
    assert!(!person.has(&row(0)));
    person.driver.press("escape");
    person.settles();
    assert!(!person.has(&row(1)));
    person.driver.click(&names::JUMP);
    person.settles();
    assert!(person.has(&row(0)));
    person.driver.click(&row(1));
    person.settles();
    assert!(!person.has(&row(1)));
    assert_eq!(person.heard.take(), []);

    person.driver.resize(size(px(1000.), px(700.)));
    assert!(!person.has(&names::JUMP));
}

#[test]
fn after_a_problem_it_loads_the_branches_again() {
    let mut person = Person::sees(told());
    let said = |person: &mut Person| {
        let heard = person.driver.heard(&names::BRANCHES_FAILED);
        heard.and_then(|heard| heard.label)
    };
    let answers = |person: &mut Person, answer: Result<Vec<String>, String>| {
        person.does(|panel, cx| panel.tell_branches(answer, cx));
        person.settles();
    };
    let branches = || Ok(vec!["feature".into(), "main".into()]);
    let opens = |person: &mut Person| {
        person.driver.click(&names::BRANCH);
        person.settles();
    };
    opens(&mut person);
    assert_eq!(said(&mut person), None);
    answers(&mut person, branches());
    person.driver.press("escape");
    person.settles();

    opens(&mut person);
    answers(&mut person, Err("no".into()));
    let failed = "Could not load branches. Reopen the picker to try again.";
    assert_eq!(said(&mut person).as_deref(), Some(failed));
    // Those of the last answer are still there.
    assert!(person.has(&branch(&names::BRANCHES, 1)));
    person.driver.press("escape");
    person.settles();

    person.branches();
    opens(&mut person);
    assert_eq!(said(&mut person).as_deref(), Some("Loading..."));
    assert_eq!(person.branches(), [BranchEvent::List]);
    answers(&mut person, branches());
    assert_eq!(said(&mut person), None);
    assert!(person.has(&branch(&names::BRANCHES, 1)));
}

#[test]
fn an_older_daemon_only_shows_the_base() {
    let mut told = told();
    let mut person = Person::sees(told.clone());
    let label = person.driver.heard(&names::BASE).and_then(|it| it.label);
    assert_eq!(label.as_deref(), Some("Change base"));
    told.sets_base = false;
    person.does(|panel, cx| panel.tell(told, cx));
    assert!(!person.has(&names::BASE));
}

#[test]
fn a_phone_changes_the_base_in_a_sheet() {
    let phone = size(px(390.), px(844.));
    let mut person = Person::sees_in(phone, Shows::Both, told());
    person.driver.click(&names::BASE);
    let bases = vec!["refs/heads/main".into(), "refs/heads/release".into()];
    person.does(|panel, cx| panel.tell_bases("", Ok(bases), cx));
    person.settles();
    let release = person.driver.find(&branch(&names::BASES, 1));
    assert!(release.expect("a row").size.width > px(300.));
    person.branches();
    person.driver.click(&branch(&names::BASES, 1));
    let set = BranchEvent::SetBase("refs/heads/release".into());
    assert_eq!(person.branches(), [set]);
}

#[test]
fn many_commits_scroll_and_few_need_little_room() {
    let mut told = told();
    let file = |at: usize| {
        Arc::new(File {
            path: format!("dirty-{at:02}.txt"),
            old_path: None,
            change: Change::Added,
            additions: 1,
            deletions: 0,
            body: Body::Binary,
        })
    };
    told.diff = Diff::Files {
        files: (0..50).map(file).collect(),
        is_too_large: false,
    };
    told.commits = commits(100);
    let mut person = Person::sees(told.clone());
    let row = |at| pressed(&names::file(at));
    person.driver.click(&names::COMMITS);
    let heading = person.driver.find(&names::COMMITS);
    let list = person.driver.find(&names::COMMIT_LIST).expect("a list");
    let first = person.driver.find(&row(0)).expect("a file");
    let last = commit("99abc");
    let wheel = |place, person: &mut Person| {
        person.driver.move_mouse(place);
        person.driver.update(|window, cx| {
            use gpui::InputEvent;
            let event = gpui::ScrollEvent {
                position: place,
                delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-9_000.))),
                ..gpui::ScrollEvent::default()
            };
            window.dispatch_event(event.to_platform_input(), cx);
        });
        person.settles();
    };
    wheel(list.center(), &mut person);
    let shown = person.driver.find(&last).expect("the last commit");
    assert!(shown.bottom() <= list.bottom());
    assert_eq!(person.driver.find(&names::COMMITS), heading);
    assert_eq!(person.driver.find(&row(0)), Some(first));
    wheel(first.center(), &mut person);
    assert!(person.has(&row(49)));
    assert_eq!(person.driver.find(&last), Some(shown));

    told.commits = commits(5);
    told.diff = Diff::default();
    person.does(|panel, cx| panel.tell(told, cx));
    person.settles();
    let list = person.driver.find(&names::COMMIT_LIST).expect("a list");
    assert!(person.has(&commit("0abc")) && person.has(&commit("4abc")));
    assert!(list.size.height < px(200.));
    assert_eq!(list.bottom(), px(700.));
}
