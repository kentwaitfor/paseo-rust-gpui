//! Uses the Git button as a person would, without a window and without a daemon.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Context, Entity, px, size};
use paseo_changes_view::{GitButton, GitButtonStyle, GitEvent, names};
use paseo_git_actions::{Action, Actions, Archiving, Base, Hosting, Progress, Repository, Ship};
use paseo_git_actions::{Situation, Upstream};
use paseo_ui::driver::Driver;
use paseo_ui::theme::Preference;

struct Person {
    driver: Driver,
    button: Entity<GitButton>,
    heard: Rc<RefCell<Vec<GitEvent>>>,
}

/// A branch of its own with changes to commit, and no remote.
fn actions(progress: impl Fn(Action) -> Progress) -> Actions {
    let repository = Repository {
        is_broken: false,
        is_dirty: true,
        is_own_worktree: false,
        base: Base {
            name: Some("refs/heads/main".into()),
            is_current: false,
            takes_merges: true,
            ahead: 1,
            behind: 0,
        },
        upstream: Upstream::None,
        ahead: None,
        behind: None,
        can_pull: false,
        can_push: false,
    };
    let situation = Situation {
        repository: &repository,
        hosting: &Hosting::default(),
        sets_auto_merge: true,
        ship: Ship::Request,
        has_shipped: false,
        archiving: Archiving::Possible,
    };
    situation.actions(progress)
}

impl Person {
    fn sees(style: GitButtonStyle, actions: Actions) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(vec![]));
        let (out, events) = (made.clone(), heard.clone());
        let area = size(px(800.), px(600.));
        let driver = Driver::open(area, Preference::Auto, move |_, cx| {
            let me = cx.entity();
            let hear = move |_: &mut GitButton, _, event: &GitEvent, _: &mut Context<GitButton>| {
                events.borrow_mut().push(event.clone());
            };
            cx.subscribe(&me, hear).detach();
            out.replace(Some(me));
            let mut button = GitButton::new(style, cx);
            button.show(actions, cx);
            button
        });
        let button = made.take().expect("it was made");
        Self {
            driver,
            button,
            heard,
        }
    }

    fn told(&mut self, actions: Actions) {
        let button = self.button.clone();
        self.driver
            .update(|_, cx| button.update(cx, |button, cx| button.show(actions, cx)));
    }

    fn heard(&self) -> Vec<GitEvent> {
        self.heard.take()
    }

    fn settles(&mut self) {
        self.driver.wait(Duration::from_millis(500));
    }
}

const fn idle(_: Action) -> Progress {
    Progress::Idle
}

fn commit_is(progress: Progress) -> impl Fn(Action) -> Progress {
    move |action| match action {
        Action::Commit => progress,
        _ => Progress::Idle,
    }
}

#[test]
fn the_likely_next_step_takes_one_press() {
    let mut person = Person::sees(GitButtonStyle::Split, actions(idle));
    person.driver.click(&names::GIT_FIRST);
    assert_eq!(person.heard(), [GitEvent::Run(Action::Commit)]);
}

#[test]
fn it_is_not_done_twice_at_a_time() {
    let running = actions(commit_is(Progress::Running));
    let mut person = Person::sees(GitButtonStyle::Split, running);
    assert!(person.driver.find(&names::GIT_RUNNING).is_some());
    person.driver.click(&names::GIT_FIRST);
    assert_eq!(person.heard(), []);

    person.told(actions(idle));
    assert!(person.driver.find(&names::GIT_RUNNING).is_none());
    person.driver.click(&names::GIT_FIRST);
    assert_eq!(person.heard(), [GitEvent::Run(Action::Commit)]);
}

#[test]
fn the_menu_has_the_others() {
    let mut person = Person::sees(GitButtonStyle::Split, actions(idle));
    person.driver.click(&names::GIT_ARROW);
    person.settles();
    let mut has = |action| person.driver.find(&names::git_item(action)).is_some();
    assert!(!has(Action::Commit));
    assert!(has(Action::Pull) && has(Action::MergeBranch) && has(Action::Archive));

    person.driver.click(&names::git_item(Action::Archive));
    person.settles();
    assert_eq!(person.heard(), [GitEvent::Run(Action::Archive)]);
    // It shows there how far it is.
    assert!(person.driver.find(&names::GIT_MENU).is_some());
}

#[test]
fn what_cannot_be_done_says_why() {
    let mut person = Person::sees(GitButtonStyle::Split, actions(idle));
    person.driver.click(&names::GIT_ARROW);
    person.settles();
    person.driver.click(&names::git_item(Action::Pull));
    person.settles();
    let offered = actions(idle);
    let pull = offered.all().find(|offer| offer.action == Action::Pull);
    let reason = pull.and_then(|pull| pull.refusal.clone());
    let reason = reason.expect("there is nothing to pull from");
    assert_eq!(person.heard(), [GitEvent::Refused(reason.into())]);
}

#[test]
fn in_the_panel_everything_is_in_the_menu() {
    let mut person = Person::sees(GitButtonStyle::Menu, actions(idle));
    assert!(person.driver.find(&names::GIT_FIRST).is_none());
    person.driver.click(&names::GIT_OPENS_MENU);
    person.settles();
    person.driver.click(&names::git_item(Action::Commit));
    person.settles();
    assert_eq!(person.heard(), [GitEvent::Run(Action::Commit)]);
}

#[test]
fn without_an_action_there_is_no_button() {
    for (style, name) in [
        (GitButtonStyle::Split, names::GIT_FIRST),
        (GitButtonStyle::Menu, names::GIT_OPENS_MENU),
    ] {
        let mut person = Person::sees(style, Actions::default());
        assert!(person.driver.find(&name).is_none());
    }
}

/// The step that a wide window has beside the menu is not in there twice.
#[test]
fn a_phone_has_every_step_once() {
    let repository = |ahead, behind| Repository {
        is_broken: false,
        is_dirty: false,
        is_own_worktree: false,
        base: Base {
            name: Some("refs/remotes/origin/main".into()),
            is_current: true,
            takes_merges: true,
            ahead,
            behind,
        },
        upstream: Upstream::Tracked,
        ahead: Some(ahead),
        behind: Some(behind),
        can_pull: true,
        can_push: true,
    };
    let order = |ahead, behind| {
        let repository = repository(ahead, behind);
        let situation = Situation {
            repository: &repository,
            hosting: &Hosting::default(),
            sets_auto_merge: true,
            ship: Ship::Request,
            has_shipped: false,
            archiving: Archiving::Possible,
        };
        let mut person = Person::sees(GitButtonStyle::Menu, situation.actions(idle));
        person.driver.click(&names::GIT_OPENS_MENU);
        person.settles();
        let all = [
            Action::Pull,
            Action::Push,
            Action::PullAndPush,
            Action::Archive,
        ];
        let mut rows: Vec<_> = all
            .into_iter()
            .map(|action| (person.driver.find(&names::git_item(action)), action))
            .map(|(row, action)| (row.expect("a row").top(), action))
            .collect();
        rows.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("a place"));
        rows.into_iter()
            .map(|(_, action)| action)
            .collect::<Vec<_>>()
    };
    use Action::{Archive, Pull, PullAndPush, Push};
    assert_eq!(order(0, 1), [Pull, Push, PullAndPush, Archive]);
    assert_eq!(order(1, 0), [Push, Pull, PullAndPush, Archive]);
}
