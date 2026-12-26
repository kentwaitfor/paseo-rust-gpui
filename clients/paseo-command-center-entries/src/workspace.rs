use std::rc::Rc;

use paseo_changes_view::git_icon;
use paseo_command_center::{Entry, Rank, Shown, SublistName};
use paseo_command_center_view::Glyph::{self, Usual};
use paseo_git_actions::{Actions, Forge, Offer};
use paseo_shortcuts::Action;
use paseo_ui::icon::Icon;
use paseo_workspaces::{Assignment, Choice as OfLabel};

use crate::build::{Choice, Made, Section, action};
use crate::{Do, Panel, Paseo, Place, TabDo};

/// How things are with the workspace that is open.
#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Workspace<'a> {
    /// `None` without Git.
    pub git: Option<&'a Actions>,
    /// `None` before it is known, or without a branch.
    pub branch: Option<&'a str>,
    /// Only counts without Git.
    pub can_archive: bool,
    /// `None` if its host has no pins.
    pub is_pinned: Option<bool>,
    pub has_setup: bool,
    /// All that its host has, in order. None while the host is away.
    pub labels: Vec<OfLabel>,
    /// How many tabs there are in the pane that has the focus.
    pub tabs: usize,
    pub open: Option<OpenTab>,
    /// Not on a phone, for example.
    pub can_split: bool,
    /// Whether pages of the web can be tabs.
    pub has_browser: bool,
}

/// The tab that shows in the pane that has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenTab {
    pub kind: TabKind,
    /// How many tabs are before it.
    pub place: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    Agent,
    Terminal,
    File,
    Other,
}

const TITLE: &str = "Workspace actions";

const WORKSPACE: Section = section("workspace");
const FILES: Section = section("workspace-files");

const fn section(source: &'static str) -> Section {
    Section {
        source,
        name: "workspace",
        rank: Rank::tenths(-10),
        title: Some(TITLE),
    }
}

/// What one can do in a workspace, whatever of it is open.
pub fn workspace(now: &Workspace<'_>) -> Vec<Rc<Entry<Paseo>>> {
    let mut made = create(now);
    made.extend(panels(now));
    made.extend(tabs(now));
    if now.can_split {
        made.extend(panes());
    }
    made.extend(git(now));
    made.extend(about(now));
    let made = made.into_iter().map(|made| WORKSPACE.action(made));
    made.chain(labels(now))
        .chain([FILES.action(search_files())])
        .collect()
}

/// Unlike the other choices, a workspace can have several, so choosing one that it has takes it away.
fn labels(now: &Workspace<'_>) -> impl Iterator<Item = Rc<Entry<Paseo>>> {
    (30..).zip(&now.labels).map(|(rank, own)| {
        let name = own.label.name.as_str();
        let choice = Choice {
            id: format!("label:{name}"),
            path: vec!["Labels".into(), name.into()],
            icon: Glyph::Label(own.label.color),
            is_chosen: own.is_assigned,
            does: Do::Label(Assignment {
                label: own.label.clone(),
                is_assigned: !own.is_assigned,
                is_new: false,
            }),
        };
        let keywords = vec!["label".into(), "tag".into(), name.into()];
        WORKSPACE.choice(Rank::from(rank), Shown::WhenTyped, keywords, choice)
    })
}

/// The same list as its shortcut opens.
fn search_files() -> Made {
    let made = action(
        "search-files",
        Rank::tenths(5),
        Usual(Icon::FileSearch),
        "Search files",
        "search files find open quick path",
        Do::Shortcut(Action::SearchFiles),
    );
    made.always()
        .opens(SublistName::Files, "Search files...", vec![])
}

fn keys(id: &str, rank: Rank, icon: Icon, title: &str, keywords: &str, shortcut: Action) -> Made {
    action(
        id,
        rank,
        Usual(icon),
        title,
        keywords,
        Do::Shortcut(shortcut),
    )
}

fn create(now: &Workspace<'_>) -> Vec<Made> {
    let agent = keys(
        "tab:new-agent",
        Rank::from(0),
        Icon::SquarePen,
        "New agent",
        "tab new agent chat",
        Action::NewAgent,
    );
    let mut made = vec![
        agent.always(),
        keys(
            "tab:new-terminal",
            Rank::from(2),
            Icon::SquareTerminal,
            "New terminal",
            "terminal shell console",
            Action::NewTerminal,
        ),
        keys(
            "tab:reopen-closed",
            Rank::tenths(35),
            Icon::RotateCcw,
            "Reopen closed tab",
            "tab reopen closed restore undo",
            Action::ReopenTab,
        ),
    ];
    if now.has_browser {
        made.push(keys(
            "tab:new-browser",
            Rank::from(3),
            Icon::Globe,
            "New browser",
            "browser web preview",
            Action::NewBrowser,
        ));
    }
    made
}

fn panels(now: &Workspace<'_>) -> Vec<Made> {
    let open = |panel: Panel, place: Place, rank: i32| {
        let (id, name, icon) = match panel {
            Panel::Changes => ("changes", "Changes", Icon::GitCompareArrows),
            Panel::Files => ("files", "Files", Icon::Files),
            Panel::ChangeRequest => ("pull-request", "Pull request", Icon::GitPullRequest),
        };
        let (suffix, title, keywords) = match place {
            Place::Usual => ("", format!("Open {name}"), "supporting"),
            Place::SidePane => (
                ":side-pane",
                format!("Open {name} in side pane"),
                "side-pane pane",
            ),
            Place::FocusedPane => (
                ":focused-pane",
                format!("Open {name} in focused pane"),
                "focused-pane pane",
            ),
        };
        action(
            format!("tab:open:{id}{suffix}"),
            Rank::from(rank),
            Usual(icon),
            title,
            &format!("open {id} tab {keywords}"),
            Do::OpenPanel(panel, place),
        )
    };
    let mut made = vec![open(Panel::Files, Place::Usual, 5)];
    if now.git.is_some() {
        made.push(open(Panel::Changes, Place::Usual, 4));
        made.push(open(Panel::ChangeRequest, Place::Usual, 6));
        if now.can_split {
            made.push(open(Panel::ChangeRequest, Place::SidePane, 14));
            made.push(open(Panel::ChangeRequest, Place::FocusedPane, 15));
        }
    }
    made
}

fn tabs(now: &Workspace<'_>) -> Vec<Made> {
    if now.tabs == 0 {
        return vec![];
    }
    let mut made = vec![
        keys(
            "tab:previous",
            Rank::from(30),
            Icon::ArrowLeft,
            "Previous tab",
            "tab previous switch navigate",
            Action::PreviousTab,
        ),
        keys(
            "tab:next",
            Rank::from(31),
            Icon::ArrowRight,
            "Next tab",
            "tab next switch navigate",
            Action::NextTab,
        ),
        keys(
            "tab:close-current",
            Rank::from(32),
            Icon::X,
            "Close current tab",
            "tab close current",
            Action::CloseTab,
        ),
    ];
    let tab = |does: TabDo, rank: i32, id: &str, icon, title: &str, keywords: &str| {
        action(
            format!("tab:{id}"),
            Rank::from(rank),
            Usual(icon),
            title,
            keywords,
            Do::Tab(does),
        )
    };
    let kind = now.open.map(|open| open.kind);
    let names = match kind {
        Some(TabKind::Agent) => Some(("Rename agent", "Copy agent id")),
        Some(TabKind::Terminal) => Some(("Rename terminal", "Copy terminal id")),
        _ => None,
    };
    if let Some((rename, copy)) = names {
        made.extend([
            tab(
                TabDo::Rename,
                33,
                "rename-current",
                Icon::Pencil,
                rename,
                "tab rename current",
            ),
            tab(
                TabDo::CopyId,
                34,
                "copy-id",
                Icon::Copy,
                copy,
                "tab copy id",
            ),
        ]);
    }
    if kind == Some(TabKind::Agent) {
        made.extend([
            tab(
                TabDo::Reload,
                35,
                "reload-current",
                Icon::RotateCw,
                "Reload agent",
                "tab agent reload",
            ),
            tab(
                TabDo::CopyResumeCommand,
                36,
                "copy-resume-command",
                Icon::Copy,
                "Copy resume command",
                "tab agent copy resume command",
            ),
        ]);
    }
    if kind == Some(TabKind::File) {
        made.extend([
            tab(
                TabDo::CopyPath,
                37,
                "copy-file-path",
                Icon::Copy,
                "Copy file path",
                "tab file copy path",
            ),
            tab(
                TabDo::RevealInFiles,
                37,
                "reveal-in-files",
                Icon::Files,
                "Reveal in Files",
                "tab file reveal files explorer",
            ),
        ]);
    }
    let place = now.open.map(|open| open.place);
    if place.is_some_and(|place| place > 0) {
        made.push(tab(
            TabDo::CloseLeft,
            38,
            "close-left",
            Icon::X,
            "Close to the left",
            "tab close left",
        ));
    }
    if place.is_some_and(|place| place + 1 < now.tabs) {
        made.push(tab(
            TabDo::CloseRight,
            39,
            "close-right",
            Icon::X,
            "Close to the right",
            "tab close right",
        ));
    }
    if now.tabs > 1 {
        made.push(tab(
            TabDo::CloseOthers,
            40,
            "close-others",
            Icon::X,
            "Close other tabs",
            "tab close others",
        ));
    }
    made
}

fn panes() -> Vec<Made> {
    let pane = |shortcut, rank: i32, id: &str, icon, title: &str, keywords: &str| {
        let id = format!("pane:{id}");
        keys(&id, Rank::from(rank), icon, title, keywords, shortcut)
    };
    let mut made = vec![
        pane(
            Action::SplitRight,
            50,
            "split-right",
            Icon::Columns,
            "Split pane right",
            "split pane vertical",
        ),
        pane(
            Action::SplitDown,
            51,
            "split-down",
            Icon::Rows,
            "Split pane down",
            "split pane horizontal",
        ),
        pane(
            Action::ClosePane,
            60,
            "close",
            Icon::X,
            "Close pane",
            "pane close",
        ),
        pane(
            Action::ToggleFocusMode,
            62,
            "focus-mode-toggle",
            Icon::ArrowDownToLine,
            FOCUS_MODE,
            "pane focus mode toggle",
        ),
    ];
    let ways = [
        ("left", Action::FocusLeft, Action::MoveTabLeft),
        ("right", Action::FocusRight, Action::MoveTabRight),
        ("up", Action::FocusUp, Action::MoveTabUp),
        ("down", Action::FocusDown, Action::MoveTabDown),
    ];
    for (rank, (way, focus, shift)) in (52..).zip(ways) {
        made.push(pane(
            focus,
            rank,
            &format!("focus-{way}"),
            Icon::Focus,
            &format!("Focus pane {way}"),
            &format!("pane focus {way}"),
        ));
        made.push(pane(
            shift,
            rank + 4,
            &format!("move-tab-{way}"),
            Icon::Move,
            &format!("Move tab {way}"),
            &format!("pane tab move {way}"),
        ));
    }
    made
}

const FOCUS_MODE: &str = "Toggle focus mode";

fn git(now: &Workspace<'_>) -> Vec<Made> {
    let Some(git) = now.git else { return vec![] };
    let offer = |offer: &Offer, rank: i32| git_action(offer, &git.forge, Rank::from(rank));
    let first = git.first.as_ref().map(|first| offer(first, 1).always());
    let others = git.all().skip(usize::from(git.first.is_some()));
    let others = (100..).zip(others).map(|(rank, other)| offer(other, rank));
    first.into_iter().chain(others).collect()
}

fn git_action(offer: &Offer, forge: &Forge, rank: Rank) -> Made {
    let id = offer.action.id();
    let icon = match git_icon(offer.action, forge) {
        (icon, None) => Usual(icon),
        (icon, Some(color)) => Glyph::Colored(icon, color),
    };
    action(
        format!("git:{id}"),
        rank,
        icon,
        offer.label.clone(),
        &format!("{id} git"),
        Do::Git(offer.action),
    )
}

fn about(now: &Workspace<'_>) -> Vec<Made> {
    let mut made = vec![
        action(
            "workspace:rename",
            Rank::from(21),
            Usual(Icon::Pencil),
            "Rename workspace",
            "rename title name label",
            Do::RenameWorkspace,
        ),
        action(
            "workspace:copy-path",
            Rank::from(22),
            Usual(Icon::Copy),
            "Copy workspace path",
            "copy path directory folder cwd",
            Do::CopyPath,
        ),
        keys(
            "workspace:toggle-explorer-sidebar",
            Rank::from(25),
            Icon::PanelRight,
            "Toggle Explorer sidebar",
            "toggle sidebar explorer files changes",
            Action::ToggleExplorer,
        ),
    ];
    if now.git.is_none() && now.can_archive {
        made.push(action(
            "workspace:archive",
            Rank::from(100),
            Usual(Icon::Archive),
            "Archive workspace",
            "archive workspace",
            Do::ArchiveWorkspace,
        ));
    }
    if let Some(is_pinned) = now.is_pinned {
        let (icon, title) = if is_pinned {
            (Icon::PinOff, "Unpin")
        } else {
            (Icon::Pin, "Pin to top")
        };
        let pin = keys(
            "workspace:pin",
            Rank::from(20),
            icon,
            title,
            "pin unpin favorite sticky",
            Action::PinWorkspace,
        );
        made.push(pin.always());
    }
    if let Some(branch) = now.branch.filter(|branch| !branch.is_empty()) {
        let copy = action(
            "workspace:copy-branch-name",
            Rank::from(23),
            Usual(Icon::GitBranch),
            "Copy branch name",
            "",
            Do::CopyBranch,
        );
        made.push(copy.found_by(&["copy", "branch", "git", branch]));
    }
    if now.has_setup {
        made.push(action(
            "workspace:show-setup",
            Rank::from(24),
            Usual(Icon::ListChecks),
            "Show setup",
            "setup provision install bootstrap",
            Do::ShowSetup,
        ));
    }
    // With panes, it is among what one can do with them.
    if !now.can_split {
        made.push(keys(
            "workspace:toggle-focus-mode",
            Rank::from(26),
            Icon::Focus,
            FOCUS_MODE,
            "toggle focus zen distraction fullscreen",
            Action::ToggleFocusMode,
        ));
    }
    made
}
