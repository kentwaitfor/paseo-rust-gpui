use std::ffi::OsString;
use std::fmt;
use std::fs::{self, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

/// The data folder of the app's daemon. Never the one of an installed Paseo, or a folder in it: a
/// daemon there belongs to that Paseo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home(PathBuf);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoHome {
    /// Nobody knows where the user's own folder is.
    NoUser,
    /// It belongs to an installed Paseo.
    OfPaseo(PathBuf),
}

impl fmt::Display for NoHome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoUser => f.write_str("The home folder is not known."),
            Self::OfPaseo(at) => write!(
                f,
                "{} belongs to an installed Paseo. This app needs a data folder of its own.",
                at.display()
            ),
        }
    }
}

impl std::error::Error for NoHome {}

impl Home {
    /// `chosen` is the folder that a test sets, where `~` stands for the user's own.
    pub fn find(user: Option<PathBuf>, chosen: Option<OsString>) -> Result<Self, NoHome> {
        let user = user.filter(|user| user.is_absolute());
        let user = user.ok_or(NoHome::NoUser)?;
        let home = match chosen.map(PathBuf::from) {
            None => user.join(".paseo-rust"),
            Some(path) => match path.strip_prefix("~") {
                Ok(rest) => user.join(rest),
                Err(_) => std::path::absolute(path).map_err(|_| NoHome::NoUser)?,
            },
        };
        if is_in(&home, &user.join(".paseo")) {
            return Err(NoHome::OfPaseo(home));
        }
        Ok(Self(home))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

/// Follows links, also when the last folders are not there yet. In doubt it says yes.
fn is_in(path: &Path, other: &Path) -> bool {
    let (path, there) = (resolve(path), resolve(other));
    let known = fs::metadata(&there).ok();
    let is_same = |at: &Path| {
        let same = |a: Metadata, b: &Metadata| (a.dev(), a.ino()) == (b.dev(), b.ino());
        let same = known
            .as_ref()
            .is_some_and(|known| fs::metadata(at).is_ok_and(|at| same(at, known)));
        // A Mac does not tell small letters from capitals, and the folder may come later.
        same || at.as_os_str().eq_ignore_ascii_case(&there)
    };
    path.ancestors().any(is_same)
}

/// The real path of the part that is there, with the rest behind it.
fn resolve(path: &Path) -> PathBuf {
    let mut real = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(real.pop()),
            Component::CurDir => {}
            part => real.push(part),
        }
        if let Ok(found) = fs::canonicalize(&real) {
            real = found;
        }
    }
    real
}
