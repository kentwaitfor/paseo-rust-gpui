use std::rc::Rc;

use paseo_command_center::{Entry, Rank, Shown, SublistName};
use paseo_command_center_view::Glyph::{self, Bold, Bolder, Usual};
use paseo_settings::ThemeChoice;
use paseo_shortcuts::Action;
use paseo_ui::icon::Icon;
use paseo_workspaces::Grouping;

use crate::build::{Choice, Made, Section, action};
use crate::{Do, Paseo};

/// How things are with the app as a whole.
#[derive(Debug, Clone, Copy)]
pub struct Root {
    pub theme: ThemeChoice,
    pub grouping: Grouping,
    /// On a phone there may be none.
    pub has_keyboard: bool,
}

const ACTIONS: Section = Section {
    source: "root",
    name: "actions",
    rank: Rank::tenths(0),
    title: Some("Actions"),
};

const THEMES: Section = Section {
    source: "root",
    name: "themes",
    rank: Rank::tenths(0),
    title: None,
};

/// What one can do wherever one is in the app.
pub fn root(now: Root) -> Vec<Rc<Entry<Paseo>>> {
    let rank = Rank::tenths;
    let keys = Do::Shortcut;
    let mut made = vec![
        action(
            "add-project",
            rank(0),
            Bold(Icon::FolderPlus),
            "Add project",
            "open project folder workspace repo",
            keys(Action::OpenProject),
        ),
        action(
            "new-workspace",
            rank(10),
            Bolder(Icon::Plus),
            "New workspace",
            "new workspace worktree branch",
            keys(Action::NewWorkspace),
        )
        .always(),
        action(
            "switch-recent-workspace",
            rank(15),
            Bold(Icon::ArrowLeftRight),
            "Switch recent workspace",
            "switch recent workspace mru previous ctrl-tab",
            Do::SwitchWorkspace,
        ),
        action(
            "import-session",
            rank(20),
            Bold(Icon::Import),
            "Import session",
            "import session terminal",
            Do::ImportSession,
        )
        .always(),
        action(
            "home",
            rank(30),
            Bold(Icon::House),
            "Home",
            "home start pair device providers",
            Do::ShowHome,
        ),
        action(
            "schedules",
            rank(50),
            Bold(Icon::CalendarClock),
            "Schedules",
            "schedules scheduled automation recurring",
            Do::ShowSchedules,
        )
        .always(),
        action(
            "settings",
            rank(60),
            Bold(Icon::Settings),
            "Settings",
            "settings preferences config configuration",
            Do::ShowSettings,
        )
        .always(),
        change_theme(now.theme),
        action(
            "toggle-left-sidebar",
            rank(80),
            Bold(Icon::PanelLeft),
            "Toggle left sidebar",
            "toggle sidebar left panel workspaces",
            keys(Action::ToggleSidebar),
        ),
        group_by(now.grouping),
    ];
    if now.has_keyboard {
        let shortcuts = action(
            "keyboard-shortcuts",
            rank(70),
            Bold(Icon::Keyboard),
            "Keyboard shortcuts",
            "keyboard shortcuts keys hotkeys",
            keys(Action::ToggleShortcuts),
        );
        made.push(shortcuts.always());
    }
    made.into_iter().map(|made| ACTIONS.action(made)).collect()
}

/// It always names a grouping that is not there now, so it never does nothing.
fn group_by(now: Grouping) -> Made {
    let (icon, title, next) = match now {
        Grouping::Project => (Icon::CircleDashed, "Group by status", Grouping::State),
        Grouping::State | Grouping::None => (Icon::Folder, "Group by project", Grouping::Project),
    };
    action(
        "sidebar-grouping",
        Rank::tenths(80),
        Bold(icon),
        title,
        "group grouping sort sidebar project status",
        Do::GroupBy(next),
    )
}

/// A theme of Paseo's own. `None` for one from a plugin.
const fn about(theme: ThemeChoice) -> Option<(&'static str, Look)> {
    Some(match theme {
        ThemeChoice::Auto => ("System", Look::OfSystem),
        ThemeChoice::Light => ("Light", Look::Light(0xff_ff_ff)),
        ThemeChoice::Dark => ("Dark", Look::Dark(0x2d_8b_62)),
        ThemeChoice::Zinc => ("Zinc", Look::Dark(0x80_80_80)),
        ThemeChoice::Midnight => ("Midnight", Look::Dark(0x4a_6b_a8)),
        ThemeChoice::Claude => ("Claude", Look::Dark(0xd9_77_57)),
        ThemeChoice::Ghostty => ("Ghostty", Look::Dark(0x8c_aa_ee)),
        ThemeChoice::Nikus => ("Nikus", Look::Dark(0xe1_cd_81)),
        ThemeChoice::PureBlack => ("Pure black", Look::Dark(0)),
        ThemeChoice::Plugin => return None,
    })
}

/// With the color of its dot.
enum Look {
    OfSystem,
    Light(u32),
    Dark(u32),
}

fn change_theme(chosen: ThemeChoice) -> Made {
    // Without the plugin that a theme is from, the app looks like the system.
    let chosen = match chosen {
        ThemeChoice::Plugin => ThemeChoice::Auto,
        own => own,
    };
    let others = ThemeChoice::ALL.iter().copied();
    let others = others.filter(|theme| *theme != ThemeChoice::Auto);
    let all = [ThemeChoice::Auto].into_iter().chain(others);
    let themes = all.filter_map(|theme| Some((theme, about(theme)?)));
    let themes = (0..).zip(themes).map(|(rank, (theme, (label, look)))| {
        let id = theme.as_str();
        let (icon, scheme) = match look {
            Look::OfSystem => (Usual(Icon::Monitor), None),
            Look::Light(color) => (Glyph::Swatch(color), Some(["light", "Light"])),
            Look::Dark(color) => (Glyph::Swatch(color), Some(["dark", "Dark"])),
        };
        let keywords = [id].into_iter().chain(scheme.into_iter().flatten());
        let choice = Choice {
            id: format!("built-in:{id}"),
            path: vec![label.into()],
            icon,
            is_chosen: theme == chosen,
            does: Do::Theme(theme),
        };
        let keywords = keywords.map(Into::into).collect();
        THEMES.choice(Rank::from(rank), Shown::Always, keywords, choice)
    });
    let made = action(
        "change-theme",
        Rank::tenths(65),
        Usual(Icon::Palette),
        "Change theme",
        "",
        Do::Nothing,
    )
    .always()
    .found_by(&["Theme", "theme change theme switch theme appearance color"])
    .opens(SublistName::Themes, "Search themes...", themes.collect());
    Made {
        value: about(chosen).map(|(label, _)| label.into()),
        ..made
    }
}
