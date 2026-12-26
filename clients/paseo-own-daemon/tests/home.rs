//! In made-up home folders.

use std::ffi::OsString;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::{env, fs, process};

use paseo_own_daemon::{Home, NoHome, environment};

/// Goes away with its test.
struct User(PathBuf);

impl User {
    fn new(name: &str) -> Self {
        let user = env::temp_dir().join(format!("paseo-home-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&user);
        fs::create_dir_all(&user).expect("a folder");
        Self(user)
    }

    fn find(&self, chosen: impl Into<OsString>) -> Result<PathBuf, NoHome> {
        let home = Home::find(Some(self.0.clone()), Some(chosen.into()))?;
        Ok(home.path().to_owned())
    }

    fn is_refused(&self, chosen: impl Into<OsString>) -> bool {
        matches!(self.find(chosen), Err(NoHome::OfPaseo(_)))
    }
}

impl Drop for User {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_app_has_a_folder_of_its_own() {
    let user = User::new("own");
    let home = Home::find(Some(user.0.clone()), None).expect("a home");
    assert_eq!(home.path(), user.0.join(".paseo-rust"));
    assert_eq!(user.find("~/other"), Ok(user.0.join("other")));
    assert_eq!(user.find("/somewhere"), Ok("/somewhere".into()));
    assert_eq!(
        user.find(user.0.join(".paseo-2")),
        Ok(user.0.join(".paseo-2"))
    );
    assert_eq!(Home::find(None, None), Err(NoHome::NoUser));
}

#[test]
fn an_installed_paseos_folder_is_refused() {
    let user = User::new("theirs");
    let check = || {
        let own = |path: &str| user.0.join(path);
        assert!(user.is_refused("~/.paseo") && user.is_refused("~/.paseo/"));
        assert!(user.is_refused("~/.paseo/in/it") && user.is_refused("~/x/../.paseo"));
        assert!(user.is_refused(own(".paseo")) && user.is_refused(own("./.paseo")));
        assert!(user.is_refused("~/.PASEO"));
        assert!(!user.is_refused("~/.paseo/../other"));
    };
    // Also before Paseo made it.
    check();
    fs::create_dir(user.0.join(".paseo")).expect("a folder");
    check();
}

#[test]
fn links_lead_to_no_other_folder() {
    let user = User::new("links");
    let own = |path: &str| user.0.join(path);
    fs::create_dir_all(own("disk/paseo")).expect("a folder");
    symlink(own("disk/paseo"), own(".paseo")).expect("a link");
    symlink(own(".paseo"), own("link")).expect("a link");
    symlink(&user.0, own("me")).expect("a link");
    for path in ["~/link", "~/link/new/one", "~/disk/paseo", "~/me/.paseo"] {
        assert!(user.is_refused(path), "{path}");
    }
    assert!(!user.is_refused("~/disk") && !user.is_refused("~/link/.."));
}

#[test]
fn the_daemon_gets_its_folder_and_no_settings_of_a_shell() {
    let user = User::new("variables");
    let home = Home::find(Some(user.0.clone()), None).expect("a home");
    let shell = [
        ("PATH", "/bin"),
        ("OPENAI_API_KEY", "made-up"),
        ("PASEO_HOME", "/elsewhere"),
        ("PASEO_LISTEN", "127.0.0.1:1"),
        ("PASEO_PASSWORD", "made-up"),
        ("PASEO_HOST", "elsewhere"),
        ("PASEO_CLI", "/old/paseo"),
    ];
    let shell = shell.map(|(name, value)| (name.into(), value.into()));
    let variables = environment(shell, &home, Some(Path::new("/app/paseo")));
    let text = |text: &OsString| text.to_str().expect("text").to_owned();
    let variables: Vec<_> = variables.iter().map(|(a, b)| (text(a), text(b))).collect();
    let expected = [
        ("OPENAI_API_KEY", "made-up"),
        ("PASEO_CLI", "/app/paseo"),
        ("PASEO_DESKTOP_MANAGED", "1"),
        ("PASEO_HOME", home.path().to_str().expect("text")),
        ("PASEO_NODE_ENV", "production"),
        ("PATH", "/bin"),
    ];
    let expected = expected.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(variables, expected);
}
