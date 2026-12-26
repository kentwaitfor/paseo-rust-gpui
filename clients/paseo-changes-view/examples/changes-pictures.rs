//! Draws the panel as `compare/changes-pictures.ts` shows it in the original, with the changes that
//! it found, without opening a window.
//!
//!   cargo run -p paseo-changes-view --example changes-pictures -- <folder> [part of a name]

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use std::{env, fs};

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Point, Window, div, point, px, size};
use jiff::Timestamp;
use paseo_changes::{Checkout, CommitDiff, Commits, Diff, Git, Tree, file};
use paseo_changes_view::{
    CommitPanel, CommitSays, GitButton, GitButtonStyle, Layout, Panel, Place, Preferences,
    Recipient, Reviews, Shows, Status, Told,
};
use paseo_client::checkouts;
use paseo_content::diff::Arrangement;
use paseo_git_actions::{
    Actions, Archiving, Base, Hosting, Progress, Repository, Ship, Situation, Upstream,
};
use paseo_protocol::{CheckoutCommitsListResponsePayload, CheckoutDiffGetResponsePayloadFilesItem};
use paseo_ui::content::Choices;
use paseo_ui::driver::{self, Step, picture_after};
use paseo_ui::file_menu::{FileAction, Offers};
use paseo_ui::font;
use paseo_ui::icon::Icon;
use paseo_ui::shortcut::Shortcut;
use paseo_ui::storage::Memory;
use paseo_ui::theme::{ActiveTheme, Preference};

const UI: &str = "Liberation Sans";

/// The panel where the original has it: in a sidebar, below its tabs.
struct Page(Entity<Panel>);

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = div().absolute().right_0().bottom_0();
        let panel = if window.viewport_size().width < px(400.) {
            panel.left_0().top(px(44.))
        } else {
            panel.left(px(880.)).top(px(36.))
        };
        let panel = panel.bg(cx.theme().colors.surface_sidebar);
        let panel = panel.child(self.0.clone());
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .font_family(font::interface(cx))
            .child(panel)
    }
}

/// The tab of a commit where the original has it, between the sidebars.
struct Tab(Entity<CommitPanel>);

impl Render for Tab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let place = div().absolute().left(px(320.)).right(px(320.));
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .font_family(UI)
            .child(place.top(px(72.)).bottom_0().child(self.0.clone()))
    }
}

/// The button where the original has it in the header.
struct Header(Entity<GitButton>);

impl Render for Header {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let place = div().absolute().right(px(358.)).top(px(4.5));
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .font_family(font::interface(cx))
            .child(place.child(self.0.clone()))
    }
}

/// What can be done in the repository that `compare/changed-repo.ts` makes.
fn actions() -> Actions {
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
        hosting: &Hosting {
            is_connected: false,
            ..Hosting::default()
        },
        sets_auto_merge: true,
        ship: Ship::Request,
        has_shipped: false,
        archiving: Archiving::Possible,
    };
    situation.actions(|_| Progress::Idle)
}

struct Case {
    name: &'static str,
    shows: Shows,
    layout: Layout,
    steps: Vec<Step>,
}

fn cases() -> Vec<Case> {
    let at = |x, y| point(px(x), px(y));
    let case = |name, shows, steps| Case {
        name,
        shows,
        layout: Layout::default(),
        steps,
    };
    let click = |place: Point<Pixels>| vec![Step::Click(place, 1)];
    let menu = |place| vec![Step::RightClick(place)];
    let mode = at(931., 89.5);
    let options = at(1185., 89.5);
    let shows_tree = Layout {
        shows_tree: true,
        ..Layout::default()
    };
    let both = Case {
        layout: shows_tree,
        ..case("both", Shows::Both, vec![])
    };
    let away = Step::MoveTo(at(5., 5.));
    let edit = |y| Step::MoveTo(at(1132., y));
    let comment = |name, steps: Vec<Step>| {
        let first = Step::MoveTo(at(980., 182.));
        case(name, Shows::Both, [vec![first], steps].concat())
    };
    let wait = vec![Step::Wait(Duration::from_millis(600))];
    let written = [
        vec![Step::MoveTo(at(100., 206.5)), Step::Click(at(35., 207.), 1)],
        wait.clone(),
        vec![
            Step::Click(at(100., 600.), 1),
            Step::Write("One line\nand another"),
            Step::Wait(Duration::from_millis(100)),
        ],
    ]
    .concat();
    vec![
        case("tree", Shows::Tree, vec![]),
        case("hover", Shows::Tree, vec![Step::MoveTo(at(1040., 220.))]),
        case("closed", Shows::Tree, click(at(1040., 156.))),
        case("file", Shows::Tree, menu(at(1040., 220.))),
        case("folder", Shows::Tree, menu(at(1040., 156.))),
        case("modes", Shows::Tree, click(mode)),
        case("options", Shows::Tree, click(options)),
        case("inline", Shows::Both, vec![]),
        case("inline-options", Shows::Both, click(options)),
        case("text-menu", Shows::Both, menu(at(980., 168.))),
        case("commits", Shows::Tree, click(at(1040., 784.))),
        case(
            "commits-hover",
            Shows::Tree,
            vec![
                Step::Click(at(1040., 784.), 1),
                Step::Wait(Duration::from_millis(100)),
                Step::MoveTo(at(1040., 762.)),
            ],
        ),
        case("commit", Shows::Changes, vec![]),
        case(
            "commit-split",
            Shows::Changes,
            vec![Step::Click(at(330., 89.5), 1), away],
        ),
        case("branches", Shows::Tree, click(at(918., 53.5))),
        case(
            "branch-tooltip",
            Shows::Tree,
            vec![Step::MoveTo(at(918., 53.5))],
        ),
        case("git", Shows::Tree, vec![]),
        case("git-hover", Shows::Tree, vec![Step::MoveTo(at(772., 17.5))]),
        case("git-open", Shows::Tree, click(at(828., 17.5))),
        both,
        case("phone", Shows::Both, vec![]),
        case("phone-git", Shows::Both, click(at(358., 65.5))),
        case("phone-jump", Shows::Both, click(at(350., 775.))),
        case("phone-branches", Shows::Both, click(at(38., 65.5))),
        comment("comment-point", vec![]),
        comment("comment-new", start(75., 0.)),
        comment(
            "comment-text",
            [start(75., 0.), vec![Step::Write("One line\nand another")]].concat(),
        ),
        comment("comment-saved", [two(0.), vec![away]].concat()),
        comment("comment-hover", [two(0.), vec![edit(230.)]].concat()),
        comment(
            "comment-edit",
            [
                two(0.),
                vec![
                    Step::Click(at(1132., 230.), 1),
                    Step::Wait(Duration::from_millis(100)),
                    Step::Write("Also: "),
                ],
            ]
            .concat(),
        ),
        comment(
            "comment-covers",
            [
                two(0.),
                vec![away, Step::Scroll(at(1000., 400.), at(0., 130.))],
            ]
            .concat(),
        ),
        comment("comment-split", [two(154.), start(57., 154.)].concat()),
        case("phone-comment", Shows::Both, written.clone()),
        case(
            "phone-commented",
            Shows::Both,
            [
                written,
                vec![Step::Click(at(325., 810.), 1)],
                wait,
                vec![away],
            ]
            .concat(),
        ),
    ]
}

/// Starts a comment on a line, as `compare/changes-pictures.ts` does. `x` is where its column begins.
fn start(y: f32, x: f32) -> Vec<Step> {
    let at = |x, y| point(px(x), px(y));
    vec![
        Step::MoveTo(at(980. + x, 107. + y)),
        Step::Click(at(915. + x, 107. + y), 1),
        Step::Wait(Duration::from_millis(100)),
    ]
}

/// Two comments on one line.
fn two(x: f32) -> Vec<Step> {
    let write = |text| {
        let save = vec![Step::Write(text), Step::Press("ctrl-enter")];
        [
            start(75., x),
            save,
            vec![Step::Wait(Duration::from_millis(100))],
        ]
        .concat()
    };
    [write(LONG), write("And this")].concat()
}

const LONG: &str =
    "This is about more than one line of the text, because it goes on and on, and then it is cut.";

fn told(files: &[CheckoutDiffGetResponsePayloadFilesItem], commits: &Commits) -> Told {
    let git = Git {
        branch: Some("feature".into()),
        base: Some("main".into()),
        is_dirty: true,
        ahead: 3,
        ..Git::default()
    };
    let files: Vec<_> = files.iter().map(|wire| Arc::new(file(wire))).collect();
    let order = Tree::new(files.iter().map(|file| &**file)).order();
    Told {
        status: Status::Known(Checkout {
            git: Some(git),
            error: None,
        }),
        diff: Diff::Files {
            files: order.into_iter().map(|at| files[at].clone()).collect(),
            is_too_large: false,
        },
        refreshes: Some(false),
        commits: commits.clone(),
        agents: vec![Recipient {
            agent: "one".into(),
            label: "one".into(),
            icon: Icon::Bot,
        }],
        ..Told::default()
    }
}

fn main() {
    let mut arguments = env::args().skip(1);
    let folder: PathBuf = arguments.next().expect("a folder").into();
    let only = arguments.next().unwrap_or_default();
    let changed = fs::read_to_string(folder.join("changed.json")).expect("the changes");
    let changed: Vec<CheckoutDiffGetResponsePayloadFilesItem> =
        serde_json::from_str(&changed).expect("files");
    let commits = fs::read_to_string(folder.join("commits.json")).expect("the commits");
    let mut commits: CheckoutCommitsListResponsePayload =
        serde_json::from_str(&commits).expect("commits");
    for commit in &mut commits.commits {
        // As fresh as in the original.
        commit.author_date = Timestamp::now().to_string();
    }
    let commits = checkouts::Commits::try_from(&commits).expect("commits");
    let commits = Commits::from(&commits);
    let commit = fs::read_to_string(folder.join("commit.json")).expect("a commit");
    let commit: Vec<CheckoutDiffGetResponsePayloadFilesItem> =
        serde_json::from_str(&commit).expect("files");
    let commit = commit.iter().map(|wire| Arc::new(file(wire))).collect();
    let commit = CommitSays::Commit(CommitDiff::Files(commit));
    let look = Choices {
        ui: UI.into(),
        mono: "Liberation Mono".into(),
        syntax: paseo_highlight::Theme::One,
    };
    let offers = Offers {
        actions: vec![
            FileAction::Open,
            FileAction::OpenToSide,
            FileAction::CopyPath,
            FileAction::CopyRelativePath,
            FileAction::Download,
            FileAction::AddToChat,
            FileAction::Duplicate,
        ],
        ..Offers::default()
    };
    for theme in driver::themes() {
        for case in cases() {
            if !case.name.contains(&only) {
                continue;
            }
            let name = format!("{}-{theme:?}-port.png", case.name).to_lowercase();
            let mut steps = vec![Step::MoveTo(point(px(300.), px(300.)))];
            steps.extend(&case.steps);
            steps.push(Step::Wait(Duration::from_secs(1)));
            let is_phone = case.name.starts_with("phone");
            let area = match is_phone {
                true => size(px(390.), px(844.)),
                false => size(px(1200.), px(800.)),
            };
            if case.shows == Shows::Changes {
                picture_after(
                    &steps,
                    &folder.join(name),
                    area,
                    Preference::Always(theme),
                    |window, cx| {
                        Tab(cx.new(|cx| {
                            let mut panel = CommitPanel::new(look.clone(), window, cx);
                            panel.tell(commit.clone(), cx);
                            panel
                        }))
                    },
                );
                continue;
            }
            if case.name.starts_with("git") {
                picture_after(
                    &steps,
                    &folder.join(name),
                    area,
                    Preference::Always(theme),
                    |_, cx| {
                        let keys = Shortcut::same("Shift+⌫");
                        Header(cx.new(|cx| {
                            let mut button = GitButton::new(GitButtonStyle::Split, cx);
                            button.set_archives(Some(keys.into()), cx);
                            button.show(actions(), cx);
                            button
                        }))
                    },
                );
                continue;
            }
            picture_after(
                &steps,
                &folder.join(name),
                area,
                Preference::Always(theme),
                |window, cx| {
                    font::choose(&["Liberation Sans".into()], &["Liberation Mono".into()], cx);
                    let panel = cx.new(|cx| {
                        let (look, offers) = (look.clone(), offers.clone());
                        let mut panel = Panel::new(case.shows, look, offers, window, cx);
                        panel.set_layout(case.layout.clone(), cx);
                        let is_inline = case.shows == Shows::Both;
                        let arrangement = match case.name.ends_with("split") {
                            true => Arrangement::Split,
                            false => Arrangement::Unified,
                        };
                        let preferences = Preferences {
                            is_inline,
                            arrangement,
                            ..Preferences::default()
                        };
                        panel.set_preferences(preferences, cx);
                        // It asks for them when somebody opens the list.
                        let commits = match case.name.starts_with("commits") {
                            true => commits.clone(),
                            false => Commits::Loading,
                        };
                        let reviews = cx.new(|_| Reviews::new(Rc::new(Memory::default())));
                        let place = Place {
                            host: "local".into(),
                            workspace: None,
                            folder: "/repo".into(),
                        };
                        panel.review(reviews, place, cx);
                        panel.tell(told(&changed, &commits), cx);
                        let branches = vec!["feature".into(), "main".into()];
                        let git = panel.git_button(cx).clone();
                        git.update(cx, |button, cx| {
                            button.set_archives(Some(Shortcut::same("Shift+⌫").into()), cx);
                            button.show(actions(), cx);
                        });
                        panel.tell_branches(Ok(branches), cx);
                        panel
                    });
                    Page(panel)
                },
            );
        }
    }
}
