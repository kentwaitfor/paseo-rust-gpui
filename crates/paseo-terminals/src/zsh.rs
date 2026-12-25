//! Makes zsh tell when a command starts and ends.

use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write as _};
use std::os::unix::fs::{
    DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _,
};
use std::path::{Path, PathBuf};

use crate::environment::Environment;

/// zsh reads the first one from its folder. It restores the user's own folder and loads the second.
const FILES: [(&str, &str); 2] = [
    (".zshenv", include_str!("zsh/zshenv")),
    (
        "paseo-integration.zsh",
        include_str!("zsh/paseo-integration.zsh"),
    ),
];

/// Changes nothing for other programs.
pub fn integrate(program: &str, mut environment: Environment) -> io::Result<Environment> {
    if program.rsplit('/').find(|name| !name.is_empty()) != Some("zsh") {
        return Ok(environment);
    }
    let folder = folder()?;
    let own = environment.insert("ZDOTDIR".into(), folder.display().to_string());
    environment.insert("PASEO_ZSH_ZDOTDIR".into(), own.unwrap_or_default());
    Ok(environment)
}

/// Written again for each terminal, because the system may clean its folder for temporary files.
fn folder() -> io::Result<PathBuf> {
    let user = rustix::process::getuid().as_raw();
    let name = format!("{user}-paseo-zsh-{}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&folder)?;
    // Everybody can guess the name, and what is in the folder runs as the user.
    let found = fs::symlink_metadata(&folder)?;
    if !found.is_dir() || found.uid() != user {
        let problem = format!("{} belongs to somebody else", folder.display());
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, problem));
    }
    fs::set_permissions(&folder, Permissions::from_mode(0o700))?;
    for (name, text) in FILES {
        if fs::read_to_string(folder.join(name)).is_ok_and(|found| found == text) {
            continue;
        }
        write(&folder, name, text)?;
    }
    Ok(folder)
}

/// A shell that starts meanwhile must not find half a file.
fn write(folder: &Path, name: &str, text: &str) -> io::Result<()> {
    static NUMBER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let number = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let new = folder.join(format!("{name}.{number}.new"));
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    options.open(&new)?.write_all(text.as_bytes())?;
    fs::rename(new, folder.join(name))
}
