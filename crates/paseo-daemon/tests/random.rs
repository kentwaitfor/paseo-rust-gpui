//! `daemon-random`: the same made-up actions on Paseo 0.22.4 and on this daemon, which have to end in the same state.
//!
//! `parity/daemon-tests/random/play.ts` starts the two daemons, each with a home folder and stand-ins of its own, and
//! compares what a client can read after each action. This file makes up the actions, and looks for the shortest series
//! that still shows a difference.
//!
//! It needs the packages in `parity` and `parity/daemon-tests`, so it only runs when asked for:
//!
//! ```sh
//! cargo test -p paseo-daemon --test random -- --ignored --nocapture
//! ```
//!
//! `DAEMON_RANDOM_CASES` and `DAEMON_RANDOM_SEED` choose how many series there are and which ones.

use std::cell::RefCell;
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{Config, RngSeed, TestCaseError, TestError, TestRunner};
use serde::{Deserialize, Serialize};

/// A place in the list of what the series made so far. The list is as long as it is, so any number fits.
type Place = u8;

/// What a client can do. Without anything that an action could be about, it does nothing.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "do", rename_all = "camelCase")]
enum Action {
    OpenProject {
        folder: &'static str,
    },
    AddProject {
        folder: &'static str,
    },
    RenameProject {
        project: Place,
        text: &'static str,
    },
    RemoveProject {
        project: Place,
    },
    /// `on` makes a new branch.
    CreateWorktree {
        text: &'static str,
        on: bool,
    },
    /// `on` forces it.
    ArchiveWorkspace {
        workspace: Place,
        on: bool,
    },
    UndoArchive {
        workspace: Place,
    },
    RestoreWorkspace {
        workspace: Place,
    },
    InspectRecovery {
        workspace: Place,
    },
    TitleWorkspace {
        workspace: Place,
        text: &'static str,
    },
    PinWorkspace {
        workspace: Place,
        on: bool,
    },
    MarkUnread {
        workspace: Place,
    },
    ClearUnread {
        workspace: Place,
    },
    LabelWorkspace {
        workspace: Place,
        text: &'static str,
        on: bool,
    },
    CreateAgent {
        workspace: Place,
        mode: Place,
        prompt: Option<&'static str>,
    },
    Send {
        agent: Place,
        prompt: &'static str,
    },
    /// To what the agent asks. `on` allows it.
    Answer {
        agent: Place,
        on: bool,
    },
    Cancel {
        agent: Place,
    },
    ArchiveAgent {
        agent: Place,
    },
    UnarchiveAgent {
        agent: Place,
    },
    DeleteAgent {
        agent: Place,
    },
    NameAgent {
        agent: Place,
        text: &'static str,
    },
    SetMode {
        agent: Place,
        mode: Place,
    },
    SetThinking {
        agent: Place,
        text: &'static str,
    },
    SetModel {
        agent: Place,
        text: &'static str,
    },
    ClearAttention {
        agent: Place,
    },
    RefreshAgent {
        agent: Place,
    },
    CreateTerminal {
        workspace: Place,
        text: &'static str,
    },
    RenameTerminal {
        terminal: Place,
        text: &'static str,
    },
    KillTerminal {
        terminal: Place,
    },
    /// By another program, in the repository.
    MakeFile {
        text: &'static str,
        number: u8,
    },
    WriteFile {
        workspace: Place,
        text: &'static str,
        number: u8,
    },
    /// `on` puts it in the folder `src`.
    CreateEntry {
        workspace: Place,
        text: &'static str,
        on: bool,
    },
    RenameEntry {
        workspace: Place,
        text: &'static str,
        name: &'static str,
    },
    DuplicateEntry {
        workspace: Place,
        text: &'static str,
    },
    DeleteEntry {
        workspace: Place,
        text: &'static str,
    },
    /// `on` takes all changes.
    Commit {
        workspace: Place,
        text: &'static str,
        on: bool,
    },
    Discard {
        workspace: Place,
        text: &'static str,
    },
    SwitchBranch {
        workspace: Place,
        text: &'static str,
    },
    RenameBranch {
        workspace: Place,
        text: &'static str,
    },
    Stash {
        workspace: Place,
    },
    Unstash {
        workspace: Place,
    },
    /// `on` looks at the agent. Otherwise the app is not to be seen.
    Look {
        agent: Place,
        on: bool,
    },
    /// Waits for the end of the turn.
    Queue {
        agent: Place,
        prompt: &'static str,
    },
    Withdraw {
        agent: Place,
    },
    Promote {
        agent: Place,
    },
    Rewind {
        agent: Place,
        number: u8,
    },
    Detach {
        agent: Place,
    },
    Type {
        terminal: Place,
        number: u8,
    },
    /// In the repository's `origin`.
    PushElsewhere {
        text: &'static str,
        number: u8,
    },
    SetBase {
        workspace: Place,
        text: &'static str,
    },
    /// `on` makes one commit of it.
    Merge {
        workspace: Place,
        text: &'static str,
        on: bool,
    },
    /// `on` needs a folder without changes.
    MergeFromBase {
        workspace: Place,
        text: &'static str,
        on: bool,
    },
    Pull {
        workspace: Place,
    },
    Push {
        workspace: Place,
    },
    Refresh {
        workspace: Place,
    },
    StartScript {
        workspace: Place,
    },
    RunSetup {
        workspace: Place,
    },
    RenameLabel {
        text: &'static str,
        name: &'static str,
        on: bool,
    },
    DeleteLabel {
        text: &'static str,
    },
    /// `own` writes to the agent instead of making a new one. `on` runs it at once.
    CreateSchedule {
        workspace: Place,
        agent: Place,
        own: bool,
        prompt: &'static str,
        text: &'static str,
        number: u8,
        on: bool,
    },
    /// `on` lets it run once.
    ChangeSchedule {
        schedule: Place,
        text: &'static str,
        on: bool,
    },
    PauseSchedule {
        schedule: Place,
    },
    ResumeSchedule {
        schedule: Place,
    },
    RunSchedule {
        schedule: Place,
    },
    DeleteSchedule {
        schedule: Place,
    },
    SetDaemon {
        number: u8,
    },
    SetProject {
        number: u8,
    },
    Reconnect,
    Restart,
}

/// An action of one of the two clients.
#[derive(Clone, Debug, Serialize)]
struct Step {
    #[serde(flatten)]
    action: Action,
    /// By the older client. Paseo's app does the others.
    second: bool,
    /// The next action comes at once.
    hurry: bool,
}

const FOLDERS: &[&str] = &["repo", "repo/src", "plain", "missing"];
const NAMES: &[&str] = &["red", "Two words", "", "  "];
const LEVELS: &[&str] = &["high", "low", "unknown", ""];
const MODELS: &[&str] = &["gpt-5.4", "gpt-5.4-mini", "unknown", ""];
const FILES: &[&str] = &["a.txt", "src/b.txt", "new.txt", "ignored"];
const BRANCHES: &[&str] = &["main", "other", "feature/one", "missing", "not a branch"];
const LABELS: &[&str] = &["red", "Two words"];
/// Those whose turn ends without the user.
const ENDING: &[&str] = &["hello", "fails", "runs"];
const PROMPTS: &[&str] = &["hello", "long", "fails", "runs", "asks", "slow"];

fn projects() -> impl Strategy<Value = Action> {
    use Action::*;
    let project = 0..4_u8;
    prop_oneof![
        4 => select(FOLDERS).prop_map(|folder| OpenProject { folder }),
        1 => select(FOLDERS).prop_map(|folder| AddProject { folder }),
        1 => (project.clone(), select(NAMES)).prop_map(|(project, text)| RenameProject { project, text }),
        1 => project.prop_map(|project| RemoveProject { project }),
    ]
}

fn workspaces() -> impl Strategy<Value = Action> {
    use Action::*;
    let workspace = || 0..4_u8;
    prop_oneof![
        4 => (select(BRANCHES), any::<bool>()).prop_map(|(text, on)| CreateWorktree { text, on }),
        3 => (workspace(), any::<bool>()).prop_map(|(workspace, on)| ArchiveWorkspace { workspace, on }),
        1 => workspace().prop_map(|workspace| UndoArchive { workspace }),
        2 => workspace().prop_map(|workspace| RestoreWorkspace { workspace }),
        1 => workspace().prop_map(|workspace| InspectRecovery { workspace }),
        1 => (workspace(), select(NAMES)).prop_map(|(workspace, text)| TitleWorkspace { workspace, text }),
        1 => (workspace(), any::<bool>()).prop_map(|(workspace, on)| PinWorkspace { workspace, on }),
        1 => workspace().prop_map(|workspace| MarkUnread { workspace }),
        1 => workspace().prop_map(|workspace| ClearUnread { workspace }),
        1 => (workspace(), select(NAMES), any::<bool>())
            .prop_map(|(workspace, text, on)| LabelWorkspace { workspace, text, on }),
        1 => (select(LABELS), select(LABELS), any::<bool>())
            .prop_map(|(text, name, on)| RenameLabel { text, name, on }),
        1 => select(LABELS).prop_map(|text| DeleteLabel { text }),
        1 => workspace().prop_map(|workspace| StartScript { workspace }),
        1 => workspace().prop_map(|workspace| RunSetup { workspace }),
    ]
}

fn agents() -> impl Strategy<Value = Action> {
    use Action::*;
    let agent = || 0..3_u8;
    let mode = || 0..3_u8;
    prop_oneof![
        5 => (0..4_u8, mode(), proptest::option::weighted(0.8, select(PROMPTS)))
            .prop_map(|(workspace, mode, prompt)| CreateAgent { workspace, mode, prompt }),
        6 => (agent(), select(PROMPTS)).prop_map(|(agent, prompt)| Send { agent, prompt }),
        3 => (agent(), any::<bool>()).prop_map(|(agent, on)| Answer { agent, on }),
        2 => agent().prop_map(|agent| Cancel { agent }),
        2 => agent().prop_map(|agent| ArchiveAgent { agent }),
        2 => agent().prop_map(|agent| UnarchiveAgent { agent }),
        1 => agent().prop_map(|agent| DeleteAgent { agent }),
        1 => (agent(), select(NAMES)).prop_map(|(agent, text)| NameAgent { agent, text }),
        1 => (agent(), mode()).prop_map(|(agent, mode)| SetMode { agent, mode }),
        1 => (agent(), select(LEVELS)).prop_map(|(agent, text)| SetThinking { agent, text }),
        1 => (agent(), select(MODELS)).prop_map(|(agent, text)| SetModel { agent, text }),
        1 => agent().prop_map(|agent| ClearAttention { agent }),
        1 => agent().prop_map(|agent| RefreshAgent { agent }),
        3 => (agent(), any::<bool>()).prop_map(|(agent, on)| Look { agent, on }),
        2 => (agent(), select(PROMPTS)).prop_map(|(agent, prompt)| Queue { agent, prompt }),
        1 => agent().prop_map(|agent| Withdraw { agent }),
        1 => agent().prop_map(|agent| Promote { agent }),
        1 => (agent(), 0..3_u8).prop_map(|(agent, number)| Rewind { agent, number }),
        1 => agent().prop_map(|agent| Detach { agent }),
    ]
}

fn files() -> impl Strategy<Value = Action> {
    use Action::*;
    let workspace = || 0..3_u8;
    let file = || select(FILES);
    prop_oneof![
        2 => (file(), 0..9_u8).prop_map(|(text, number)| MakeFile { text, number }),
        2 => (workspace(), file(), 0..9_u8)
            .prop_map(|(workspace, text, number)| WriteFile { workspace, text, number }),
        1 => (workspace(), file(), any::<bool>())
            .prop_map(|(workspace, text, on)| CreateEntry { workspace, text, on }),
        1 => (workspace(), file(), file())
            .prop_map(|(workspace, text, name)| RenameEntry { workspace, text, name }),
        1 => (workspace(), file()).prop_map(|(workspace, text)| DuplicateEntry { workspace, text }),
        1 => (workspace(), file()).prop_map(|(workspace, text)| DeleteEntry { workspace, text }),
        3 => (workspace(), file(), any::<bool>())
            .prop_map(|(workspace, text, on)| Commit { workspace, text, on }),
        1 => (workspace(), file()).prop_map(|(workspace, text)| Discard { workspace, text }),
        2 => (workspace(), select(BRANCHES))
            .prop_map(|(workspace, text)| SwitchBranch { workspace, text }),
        1 => (workspace(), select(BRANCHES))
            .prop_map(|(workspace, text)| RenameBranch { workspace, text }),
        1 => workspace().prop_map(|workspace| Stash { workspace }),
        1 => workspace().prop_map(|workspace| Unstash { workspace }),
        2 => (file(), 0..9_u8).prop_map(|(text, number)| PushElsewhere { text, number }),
        1 => (workspace(), select(BRANCHES)).prop_map(|(workspace, text)| SetBase { workspace, text }),
        2 => (workspace(), select(BRANCHES), any::<bool>())
            .prop_map(|(workspace, text, on)| Merge { workspace, text, on }),
        2 => (workspace(), select(BRANCHES), any::<bool>())
            .prop_map(|(workspace, text, on)| MergeFromBase { workspace, text, on }),
        1 => workspace().prop_map(|workspace| Pull { workspace }),
        1 => workspace().prop_map(|workspace| Push { workspace }),
        1 => workspace().prop_map(|workspace| Refresh { workspace }),
    ]
}

fn terminals() -> impl Strategy<Value = Action> {
    use Action::*;
    let terminal = || 0..3_u8;
    prop_oneof![
        2 => (0..3_u8, select(NAMES)).prop_map(|(workspace, text)| CreateTerminal { workspace, text }),
        1 => (terminal(), select(NAMES)).prop_map(|(terminal, text)| RenameTerminal { terminal, text }),
        1 => terminal().prop_map(|terminal| KillTerminal { terminal }),
        3 => (terminal(), any::<u8>()).prop_map(|(terminal, number)| Type { terminal, number }),
    ]
}

fn schedules() -> impl Strategy<Value = Action> {
    use Action::*;
    let schedule = || 0..2_u8;
    let new = (
        0..3_u8,
        0..3_u8,
        any::<bool>(),
        select(ENDING),
        select(NAMES),
        0..3_u8,
        any::<bool>(),
    );
    prop_oneof![
        4 => new.prop_map(|(workspace, agent, own, prompt, text, number, on)| CreateSchedule {
            workspace, agent, own, prompt, text, number, on,
        }),
        1 => (schedule(), select(NAMES), any::<bool>())
            .prop_map(|(schedule, text, on)| ChangeSchedule { schedule, text, on }),
        1 => schedule().prop_map(|schedule| PauseSchedule { schedule }),
        1 => schedule().prop_map(|schedule| ResumeSchedule { schedule }),
        2 => schedule().prop_map(|schedule| RunSchedule { schedule }),
        1 => schedule().prop_map(|schedule| DeleteSchedule { schedule }),
    ]
}

fn settings() -> impl Strategy<Value = Action> {
    prop_oneof![
        any::<u8>().prop_map(|number| Action::SetDaemon { number }),
        any::<u8>().prop_map(|number| Action::SetProject { number }),
    ]
}

/// It begins with a project, because hardly anything works without one.
fn series() -> impl Strategy<Value = Vec<Step>> {
    let first = select(&["repo", "plain"][..]).prop_map(|folder| Action::OpenProject { folder });
    let action = prop_oneof![
        2 => projects(),
        4 => workspaces(),
        7 => agents(),
        4 => files(),
        2 => terminals(),
        2 => schedules(),
        2 => settings(),
        1 => Just(Action::Reconnect),
        1 => Just(Action::Restart),
    ];
    let hurry = || proptest::bool::weighted(0.4);
    let step = |(action, second, hurry)| Step {
        action,
        second,
        hurry,
    };
    let first = (first, any::<bool>(), hurry()).prop_map(step);
    let others = (action, any::<bool>(), hurry()).prop_map(step);
    (first, prop::collection::vec(others, 1..12)).prop_map(|(first, others)| {
        let mut all = vec![first];
        all.extend(others);
        all
    })
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Seen {
    Different {
        after: usize,
        differences: Vec<String>,
    },
    /// The comparison itself did not work.
    Failed { failed: String },
}

/// The program that plays series on both daemons.
struct Stage {
    program: Child,
    series: ChildStdin,
    seen: BufReader<ChildStdout>,
}

impl Stage {
    #[expect(
        clippy::disallowed_methods,
        reason = "the rule is about the daemon's own code"
    )]
    fn open() -> Self {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../parity/daemon-tests");
        let mut program = Command::new("node");
        if cfg!(target_os = "macos") {
            program.args(["sandbox.mjs", "node"]);
        }
        let mut program = program
            .arg("random/play.ts")
            .current_dir(folder)
            .env("PARITY_DAEMON", env!("CARGO_BIN_EXE_paseo-daemon"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("node has to be installed");
        Self {
            series: program.stdin.take().unwrap(),
            seen: BufReader::new(program.stdout.take().unwrap()),
            program,
        }
    }

    /// `None` if both ended in the same state.
    fn play(&mut self, series: &[Step]) -> Option<Seen> {
        writeln!(self.series, "{}", serde_json::to_string(series).unwrap()).unwrap();
        let mut line = String::new();
        self.seen.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error}: {line}"))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

fn number(name: &str, usual: u32) -> u32 {
    env::var(name).map_or(usual, |text| text.parse().expect(name))
}

#[test]
#[ignore = "needs the packages in parity"]
fn both_daemons_end_in_the_same_state() {
    let config = Config {
        cases: number("DAEMON_RANDOM_CASES", 24),
        rng_seed: RngSeed::Fixed(number("DAEMON_RANDOM_SEED", 1).into()),
        failure_persistence: None,
        max_shrink_iters: 60,
        ..Config::default()
    };
    let stage = RefCell::new(Stage::open());
    let result =
        TestRunner::new(config).run(&series(), |series| match stage.borrow_mut().play(&series) {
            None => Ok(()),
            Some(Seen::Failed { failed }) => panic!("{failed}"),
            Some(Seen::Different { after, differences }) => {
                let place = format!("after action {after}, {:?}", series[after]);
                Err(TestCaseError::fail(format!(
                    "{place}:\n{}",
                    differences.join("\n")
                )))
            }
        });
    if let Err(TestError::Fail(why, series)) = &result {
        let series = serde_json::to_string(series).unwrap();
        panic!("The daemons differ {why}\nThe series: {series}");
    }
    result.unwrap();
}
