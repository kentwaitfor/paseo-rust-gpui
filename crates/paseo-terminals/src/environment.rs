//! What a program in a terminal finds in its environment.

use std::collections::BTreeMap;
use std::path::Path;

use paseo_screen::ColorScheme;
use serde::{Deserialize, Serialize};

pub type Environment = BTreeMap<String, String>;

/// About the daemon and the program that started it. A terminal must not take them for its own.
const FOREIGN: [&str; 6] = [
    "PASEO_NODE_ENV",
    "PASEO_DESKTOP_MANAGED",
    "PASEO_SUPERVISED",
    "ELECTRON_RUN_AS_NODE",
    "ELECTRON_NO_ATTACH_CONSOLE",
    "ESBUILD_BINARY_PATH",
];

/// Set by an AppImage for the program in it.
const APP_IMAGE: [&str; 5] = [
    "APPIMAGE",
    "APPDIR",
    "ARGV0",
    "OWD",
    "APPIMAGE_LIBRARY_PATH",
];

/// The lists that an AppImage adds its own folders to, with what stands between two of them.
const APP_IMAGE_LISTS: [(&str, &[char]); 4] = [
    ("PATH", &[':']),
    ("LD_LIBRARY_PATH", &[':', ';']),
    ("XDG_DATA_DIRS", &[':']),
    ("GSETTINGS_SCHEMA_DIR", &[':']),
];

/// Where a terminal starts from.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    /// The daemon's own environment. A terminal can be started by a program that outlived the
    /// daemon that knew it.
    pub environment: Environment,
    /// Paseo's command line program, which terminals find first.
    pub cli: Option<String>,
}

impl Start {
    /// The program that a terminal without a command runs.
    pub fn shell(&self) -> &str {
        let shell = self.environment.get("SHELL").map(String::as_str);
        shell.filter(|shell| !shell.is_empty()).unwrap_or("/bin/sh")
    }

    /// The environment of one terminal. `own` counts more than the daemon's.
    pub fn environment(&self, own: &Environment, scheme: ColorScheme, cwd: &str) -> Environment {
        let mut all = self.environment.clone();
        all.extend(own.clone());
        let mut set = |name: &str, value: &str| all.insert(name.into(), value.into());
        set("TERM", "xterm-256color");
        // Programs know it as one that supports many keys and colors.
        set("TERM_PROGRAM", "kitty");
        if !own
            .keys()
            .any(|name| name.eq_ignore_ascii_case("COLORFGBG"))
        {
            let colors = match scheme {
                ColorScheme::Dark => "15;0",
                ColorScheme::Light => "0;15",
            };
            set("COLORFGBG", colors);
        }
        set("PWD", cwd);
        for name in FOREIGN {
            all.remove(name);
        }
        if cfg!(target_os = "linux") {
            forget_desktop(&mut all);
        }
        if let Some(cli) = &self.cli {
            if let Some(folder) = Path::new(cli).parent().and_then(Path::to_str) {
                put_first(&mut all, folder);
            }
            all.insert("PASEO_HOOK_CLI".into(), cli.clone());
        }
        all
    }
}

/// The variable with the folders of programs, whatever its case.
pub fn path_of(environment: &Environment) -> Option<&str> {
    environment.get(path_name(environment)).map(String::as_str)
}

fn path_name(environment: &Environment) -> &str {
    let mut names = environment.keys().map(String::as_str);
    let is_path = |name: &&str| name.eq_ignore_ascii_case("PATH");
    names.find(is_path).unwrap_or("PATH")
}

fn put_first(environment: &mut Environment, folder: &str) {
    let name = path_name(environment).to_owned();
    let path = environment.entry(name).or_default();
    let others = path
        .split(':')
        .filter(|one| !one.is_empty() && *one != folder);
    let all: Vec<_> = std::iter::once(folder).chain(others).collect();
    *path = all.join(":");
}

/// Removes what belongs to the desktop program on Linux and to its package.
fn forget_desktop(environment: &mut Environment) {
    let is_paseo = |name: &mut String| name == "Paseo.desktop" || name == "paseo-desktop.desktop";
    if environment.get_mut("CHROME_DESKTOP").is_some_and(is_paseo) {
        environment.remove("CHROME_DESKTOP");
    }
    environment.remove("PASEO_DESKTOP_SANDBOX_REASON");
    let is_set = |name| environment.get(name).is_some_and(|value| !value.is_empty());
    if !is_set("APPIMAGE") && !is_set("APPDIR") {
        return;
    }
    let package = environment.get("APPDIR").and_then(|folder| normal(folder));
    for name in APP_IMAGE {
        environment.remove(name);
    }
    let Some(package) = package else { return };
    let is_in_package = |folder: &str| {
        let rest = normal(folder);
        let rest = rest
            .as_deref()
            .and_then(|folder| folder.strip_prefix(package.as_str()));
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    for (name, between) in APP_IMAGE_LISTS {
        let Some(list) = environment.get_mut(name) else {
            continue;
        };
        let folders = || list.split(between);
        if folders().any(is_in_package) {
            let kept: Vec<_> = folders().filter(|folder| !is_in_package(folder)).collect();
            *list = kept.join(":");
        }
        if list.is_empty() {
            environment.remove(name);
        }
    }
}

/// A whole path without `.`, `..` and slashes at the end. `None` for any other path, and for `/`.
fn normal(path: &str) -> Option<String> {
    let mut names = vec![];
    for name in path.strip_prefix('/')?.split('/') {
        match name {
            "" | "." => {}
            ".." => drop(names.pop()),
            name => names.push(name),
        }
    }
    (!names.is_empty()).then(|| format!("/{}", names.join("/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(pairs: &[(&str, &str)]) -> Environment {
        let pairs = pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()));
        pairs.collect()
    }

    fn start(pairs: &[(&str, &str)], cli: Option<&str>) -> Start {
        let (environment, cli) = (of(pairs), cli.map(str::to_owned));
        Start { environment, cli }
    }

    #[test]
    fn a_program_finds_paseo_and_not_the_daemon() {
        let start = start(
            &[
                ("PATH", "/bin::/paseo/bin:/usr/bin"),
                ("PASEO_SUPERVISED", "1"),
                ("A", "1"),
                ("B", "1"),
                ("PWD", "/x"),
            ],
            Some("/paseo/bin/paseo"),
        );
        let own = of(&[("B", "2"), ("TERM", "dumb")]);
        let all = start.environment(&own, ColorScheme::Dark, "/work");
        let expected = of(&[
            ("PATH", "/paseo/bin:/bin:/usr/bin"),
            ("PASEO_HOOK_CLI", "/paseo/bin/paseo"),
            ("A", "1"),
            ("B", "2"),
            ("PWD", "/work"),
            ("TERM", "xterm-256color"),
            ("TERM_PROGRAM", "kitty"),
            ("COLORFGBG", "15;0"),
        ]);
        assert_eq!(all, expected);
    }

    #[test]
    fn a_program_is_told_the_colors_unless_somebody_chose_them() {
        let start = start(&[("COLORFGBG", "9;9")], None);
        let colors =
            |own: &[_], scheme| start.environment(&of(own), scheme, "/")["COLORFGBG"].clone();
        assert_eq!(colors(&[], ColorScheme::Dark), "15;0");
        assert_eq!(colors(&[], ColorScheme::Light), "0;15");
        assert_eq!(colors(&[("COLORFGBG", "7;0")], ColorScheme::Light), "7;0");
    }

    #[test]
    fn the_shell_is_the_one_of_the_user() {
        assert_eq!(start(&[("SHELL", "/bin/zsh")], None).shell(), "/bin/zsh");
        assert_eq!(start(&[("SHELL", "")], None).shell(), "/bin/sh");
        assert_eq!(start(&[], None).shell(), "/bin/sh");
    }

    #[test]
    fn nothing_is_left_of_the_package_of_the_desktop_program() {
        let mut all = of(&[
            ("CHROME_DESKTOP", "Paseo.desktop"),
            ("PASEO_DESKTOP_SANDBOX_REASON", "x"),
            ("APPIMAGE", "/a.AppImage"),
            ("APPDIR", "/tmp/.mount/"),
            (
                "PATH",
                "/tmp/.mount/usr/bin:/bin:/tmp/.mounted:/tmp//.mount",
            ),
            ("LD_LIBRARY_PATH", "/tmp/.mount/lib;/tmp/.mount"),
            ("XDG_DATA_DIRS", ""),
        ]);
        forget_desktop(&mut all);
        assert_eq!(all, of(&[("PATH", "/bin:/tmp/.mounted")]));
        // Without the package, the same variables mean something else.
        let mut other = of(&[
            ("CHROME_DESKTOP", "x.desktop"),
            ("OWD", "/a"),
            ("XDG_DATA_DIRS", ""),
        ]);
        let before = other.clone();
        forget_desktop(&mut other);
        assert_eq!(other, before);
    }
}
