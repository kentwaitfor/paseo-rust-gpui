//! The programs that Paseo knows, in its order.

use std::io;

use paseo_shell_environment::System;

use crate::launch::Request;
use crate::machine::Machine;
use crate::path::trim;
use crate::xcode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Editor,
    FileManager,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// The name of its picture among those of Paseo's desktop app.
    Picture(&'static str),
    Folder,
    Terminal,
}

/// A program that is on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    pub icon: Icon,
}

#[derive(Debug)]
pub(crate) struct Program {
    pub offer: Offer,
    pub way: Way,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Way {
    /// It has a command.
    Command {
        names: &'static [&'static str],
        /// Where else the command is on a Mac, from a folder with programs.
        in_apps: &'static [&'static str],
        /// The program on a Mac, which can do without the command.
        app: Option<&'static str>,
        grammar: Grammar,
    },
    Xcode,
    /// Shows a file in its folder, or the folder. It's always there.
    FileManager(System),
}

/// How a command takes the workspace, a file and a place in it.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Grammar {
    /// `workspace --goto file:line:column`
    Goto,
    /// The same after the word `ide`.
    IdeGoto,
    /// `workspace file:line:column`
    Place,
    /// `--line line --column column workspace file`
    Flags,
    /// `workspace --line line --column column file`
    FlagsBetween,
}

impl Grammar {
    pub(crate) fn arguments(self, request: &Request) -> Vec<String> {
        let workspace = request.workspace.clone();
        let Some(file) = &request.file else {
            return match self {
                Self::IdeGoto => vec!["ide".into(), workspace],
                _ => vec![workspace],
            };
        };
        let place = match (request.line, request.column) {
            (None, _) => file.clone(),
            (Some(line), None) => format!("{file}:{line}"),
            (Some(line), Some(column)) => format!("{file}:{line}:{column}"),
        };
        let line = request.line.map(|line| ["--line".into(), line.to_string()]);
        let column = request
            .column
            .map(|column| ["--column".into(), column.to_string()]);
        let flags = line.into_iter().chain(column).flatten();
        match self {
            Self::Goto | Self::IdeGoto => {
                let ide = matches!(self, Self::IdeGoto).then(|| "ide".to_owned());
                let goto = request.line.map(|_| "--goto".to_owned());
                let all = ide.into_iter().chain([workspace]).chain(goto);
                all.chain([place]).collect()
            }
            Self::Place => vec![workspace, place],
            Self::Flags => flags.chain([workspace, file.clone()]).collect(),
            Self::FlagsBetween => {
                let start = std::iter::once(workspace);
                start.chain(flags).chain([file.clone()]).collect()
            }
        }
    }
}

const fn editor(id: &'static str, label: &'static str, icon: Icon, way: Way) -> Program {
    let kind = Kind::Editor;
    Program {
        offer: Offer {
            id,
            label,
            kind,
            icon,
        },
        way,
    }
}

const fn code(
    names: &'static [&'static str],
    in_apps: &'static [&'static str],
    app: Option<&'static str>,
    grammar: Grammar,
) -> Way {
    Way::Command {
        names,
        in_apps,
        app,
        grammar,
    }
}

/// An editor of JetBrains.
const fn jetbrains(
    id: &'static str,
    label: &'static str,
    icon: Icon,
    names: &'static [&'static str],
) -> Program {
    editor(id, label, icon, code(names, &[], None, Grammar::Flags))
}

const fn file_manager(
    id: &'static str,
    label: &'static str,
    icon: Icon,
    system: System,
) -> Program {
    let kind = Kind::FileManager;
    Program {
        offer: Offer {
            id,
            label,
            kind,
            icon,
        },
        way: Way::FileManager(system),
    }
}

pub(crate) const PROGRAMS: [Program; 24] = [
    editor(
        "cursor",
        "Cursor",
        Icon::Picture("cursor.png"),
        code(
            &["cursor"],
            &["Cursor.app/Contents/Resources/app/bin/cursor"],
            Some("Cursor"),
            Grammar::Goto,
        ),
    ),
    editor(
        "trae",
        "Trae",
        Icon::Terminal,
        code(&["trae"], &[], None, Grammar::Goto),
    ),
    editor(
        "kiro",
        "Kiro",
        Icon::Terminal,
        code(&["kiro"], &[], None, Grammar::IdeGoto),
    ),
    editor(
        "vscode",
        "VS Code",
        Icon::Picture("vscode.png"),
        code(
            &["code"],
            &["Visual Studio Code.app/Contents/Resources/app/bin/code"],
            Some("Visual Studio Code"),
            Grammar::Goto,
        ),
    ),
    editor(
        "vscode-insiders",
        "VS Code Insiders",
        Icon::Terminal,
        code(
            &["code-insiders"],
            &["Visual Studio Code - Insiders.app/Contents/Resources/app/bin/code"],
            Some("Visual Studio Code - Insiders"),
            Grammar::Goto,
        ),
    ),
    editor(
        "vscodium",
        "VSCodium",
        Icon::Terminal,
        code(
            &["codium"],
            &["VSCodium.app/Contents/Resources/app/bin/codium"],
            Some("VSCodium"),
            Grammar::Goto,
        ),
    ),
    editor(
        "zed",
        "Zed",
        Icon::Picture("zed.png"),
        code(
            &["zed", "zeditor", "dev.zed.Zed"],
            &[],
            Some("Zed"),
            Grammar::Place,
        ),
    ),
    editor(
        "antigravity",
        "Antigravity",
        Icon::Picture("antigravity.png"),
        // Its name was `antigravity` before. Now that is the name of another program on a Mac.
        code(
            &["antigravity-ide", "antigravity"],
            &[
                "Antigravity IDE.app/Contents/Resources/app/bin/antigravity-ide",
                "Antigravity.app/Contents/Resources/app/bin/antigravity",
            ],
            Some("Antigravity IDE"),
            Grammar::Goto,
        ),
    ),
    editor(
        "android-studio",
        "Android Studio",
        Icon::Picture("android-studio.png"),
        code(
            &["studio", "studio64"],
            &["Android Studio.app/Contents/MacOS/studio"],
            None,
            Grammar::FlagsBetween,
        ),
    ),
    editor("xcode", "Xcode", Icon::Picture("xcode.png"), Way::Xcode),
    jetbrains(
        "intellij-idea",
        "IntelliJ IDEA",
        Icon::Terminal,
        &["idea", "idea64"],
    ),
    jetbrains("aqua", "Aqua", Icon::Terminal, &["aqua", "aqua64"]),
    jetbrains("clion", "CLion", Icon::Terminal, &["clion", "clion64"]),
    jetbrains(
        "datagrip",
        "DataGrip",
        Icon::Terminal,
        &["datagrip", "datagrip64"],
    ),
    jetbrains(
        "dataspell",
        "DataSpell",
        Icon::Terminal,
        &["dataspell", "dataspell64"],
    ),
    jetbrains("goland", "GoLand", Icon::Terminal, &["goland", "goland64"]),
    jetbrains(
        "phpstorm",
        "PhpStorm",
        Icon::Terminal,
        &["phpstorm", "phpstorm64"],
    ),
    jetbrains(
        "pycharm",
        "PyCharm",
        Icon::Terminal,
        &["pycharm", "pycharm64"],
    ),
    jetbrains("rider", "Rider", Icon::Terminal, &["rider", "rider64"]),
    jetbrains(
        "rubymine",
        "RubyMine",
        Icon::Terminal,
        &["rubymine", "rubymine64"],
    ),
    jetbrains(
        "rustrover",
        "RustRover",
        Icon::Terminal,
        &["rustrover", "rustrover64"],
    ),
    jetbrains(
        "webstorm",
        "WebStorm",
        Icon::Picture("webstorm.png"),
        &["webstorm", "webstorm64"],
    ),
    file_manager(
        "finder",
        "Finder",
        Icon::Picture("finder.png"),
        System::MacOs,
    ),
    file_manager("file-manager", "Files", Icon::Folder, System::Linux),
];

impl Way {
    /// The names of its command and all places where it can be on this device.
    pub(crate) fn commands(self, machine: &Machine<'_>) -> Vec<String> {
        let Self::Command { names, in_apps, .. } = self else {
            return Vec::new();
        };
        let mut commands: Vec<_> = names.iter().map(|&name| name.to_owned()).collect();
        if machine.system == System::MacOs {
            let own = machine
                .variable("HOME")
                .map(|home| format!("{home}/Applications"));
            for folder in std::iter::once("/Applications".to_owned()).chain(own) {
                commands.extend(in_apps.iter().map(|path| format!("{folder}/{path}")));
            }
        }
        commands
    }

    pub(crate) fn is_there(self, machine: &Machine<'_>) -> bool {
        match self {
            Self::Command { app, .. } => {
                machine.find_command(&self.commands(machine)).is_some()
                    || app.is_some_and(|app| machine.find_app(app).is_some())
            }
            Self::Xcode => machine.find_app(xcode::APP).is_some(),
            Self::FileManager(system) => system == machine.system,
        }
    }
}

/// The programs that are on this device. Xcode is only among them for a `workspace` that it can open.
///
/// Fails if the folder of the workspace is there and can't be listed for a strange reason. Paseo offers
/// nothing at all then.
pub fn offered(machine: &Machine<'_>, workspace: Option<&str>) -> io::Result<Vec<Offer>> {
    let workspace = workspace.map(trim).filter(|path| path.starts_with('/'));
    let mut offers = Vec::new();
    for program in &PROGRAMS {
        if !program.way.is_there(machine) {
            continue;
        }
        if matches!(program.way, Way::Xcode) {
            let Some(workspace) = workspace else { continue };
            if !xcode::can_open(workspace, machine)? {
                continue;
            }
        }
        offers.push(program.offer);
    }
    Ok(offers)
}
