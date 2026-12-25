//! Copies the ignored files that a project names in its `.worktreeinclude` into a new worktree.

use std::collections::HashSet;
use std::fs::{self, Metadata, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use paseo_core::git::{BadPath, INCLUDES, Includes, steps};

use crate::adapters::git::command::{Call, Failure};
use crate::adapters::git::git;

/// In Paseo, a plugin does this, which has to be done after this time.
const LIMIT: Duration = Duration::from_secs(30);
/// How much Git may print about the files, in bytes.
const LONGEST: usize = 64 * 1024 * 1024;

/// Why the files were not copied. The texts are Paseo's, because clients show them.
#[derive(Debug, thiserror::Error)]
pub enum NotIncluded {
    #[error(transparent)]
    BadPath(#[from] BadPath),
    #[error("Refusing to copy \"{file}\": destination path component \"{step}\" is a symlink")]
    Link { file: String, step: String },
    #[error("Cannot copy \"{file}\": destination path component \"{step}\" is not a directory")]
    NoFolder { file: String, step: String },
    #[error("Plugin RPC timed out: worktree-include.hook")]
    TookTooLong,
    #[error(transparent)]
    Git(#[from] Failure),
    #[error(transparent)]
    System(#[from] io::Error),
}

/// What happened to the files that a project names.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Included {
    pub copied: Vec<String>,
    /// These are there already, or Git does not ignore them there.
    pub skipped: Vec<String>,
}

/// Copies the files from the checkout at `source` to the worktree at `root`. Git has to ignore them in both.
pub async fn include(source: &str, root: &str) -> Result<Included, NotIncluded> {
    let done = tokio::time::timeout(LIMIT, copy_all(source, root)).await;
    done.unwrap_or(Err(NotIncluded::TookTooLong))
}

async fn copy_all(source: &str, root: &str) -> Result<Included, NotIncluded> {
    let list = Path::new(source).join(INCLUDES);
    if !list.exists() {
        return Ok(Included::default());
    }
    let files = ignored(source, &[], &find(source, &list).await?).await?;
    if files.is_empty() {
        return Ok(Included::default());
    }
    let mut wanted = Vec::with_capacity(files.len());
    for file in &files {
        let steps = steps(file)?;
        // Git must not follow a link either.
        refuse_links(root, file, &steps)?;
        wanted.push((file, steps));
    }
    let ignored_there = ignored(root, &[], &files).await?;
    let ignored_there: HashSet<_> = ignored_there.into_iter().collect();
    let mut included = Included::default();
    for (file, steps) in wanted {
        let is_copied = ignored_there.contains(file) && {
            let (from, to) = (Path::new(source).join(file), make_way(root, file, &steps)?);
            let file = file.clone();
            let copy = tokio::task::spawn_blocking(move || copy(&from, &to, &file));
            copy.await.map_err(io::Error::other)??
        };
        match is_copied {
            true => included.copied.push(file.clone()),
            false => included.skipped.push(file.clone()),
        }
    }
    Ok(included)
}

/// Everything that Git ignores and that the project names.
async fn find(source: &str, list: &Path) -> Result<Vec<String>, NotIncluded> {
    let listing = ["ls-files", "--others", "--ignored", "-z"];
    let all = ["--exclude-standard", "--directory"];
    let entries = names(Call::new(source, &listing).and(&all)).await?;
    if entries.is_empty() {
        return Ok(entries);
    }
    let is_set = git(source, &["config", "--type=bool", "core.ignoreCase"]).await;
    let ignores_case = is_set.as_deref() == Some("true");
    let text = tokio::fs::read(list).await?;
    let includes = Includes::read(&String::from_utf8_lossy(&text), ignores_case);
    let named: HashSet<_> = named(list, &entries, ignores_case).await?;

    let (folders, files): (Vec<_>, Vec<_>) =
        entries.into_iter().partition(|entry| entry.ends_with('/'));
    let mut found = Distinct::default();
    found.extend(files.into_iter().filter(|file| named.contains(file)));
    let mut places = Distinct::default();
    // Git also lists a new folder with ignored files in it. It lists those by themselves, too.
    for folder in ignored(source, &[], &folders).await? {
        match named.contains(&folder) {
            true => places.extend([folder]),
            false => places.extend(includes.places_in(&folder)),
        }
    }
    let patterns = format!("--exclude-from={INCLUDES}");
    for places in includes.searches(&places.list) {
        let search = Call::new(source, &listing).and(&[&patterns, "--"]);
        let places: Vec<&str> = places.iter().map(String::as_str).collect();
        found.extend(names(search.and(&places)).await?);
    }
    Ok(found.list)
}

/// Every name once, in the order in which they came.
#[derive(Default)]
struct Distinct {
    list: Vec<String>,
    known: HashSet<String>,
}

impl Distinct {
    fn extend(&mut self, names: impl IntoIterator<Item = String>) {
        for name in names {
            if self.known.insert(name.clone()) {
                self.list.push(name);
            }
        }
    }
}

/// The entries that the project names. Git finds that out in an empty repository, where nothing else is ignored.
async fn named(
    list: &Path,
    entries: &[String],
    ignores_case: bool,
) -> Result<HashSet<String>, NotIncluded> {
    let empty = Empty::new()?;
    let folder = empty.0.to_string_lossy();
    // The user's template for new repositories can ignore something, too.
    let init = Call::new(&folder, &["init", "-q", "--template="]);
    init.changes().run().await?;
    let list = format!("core.excludesFile={}", list.display());
    let case = format!("core.ignoreCase={ignores_case}");
    let found = ignored(&folder, &["-c", &list, "-c", &case], entries).await?;
    Ok(found.into_iter().collect())
}

/// An empty folder that goes away again.
struct Empty(PathBuf);

impl Empty {
    fn new() -> io::Result<Self> {
        let name = format!("paseo-worktree-include-{}", uuid::Uuid::new_v4());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for Empty {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            tracing::warn!(%error, "cannot delete a temporary folder");
        }
    }
}

/// Those of the paths that Git ignores in this checkout.
async fn ignored(
    checkout: &str,
    settings: &[&str],
    paths: &[String],
) -> Result<Vec<String>, Failure> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    // Without the start, a name such as `:(x` would have a meaning of its own.
    let paths = paths.iter().map(|path| format!("./{path}\0")).collect();
    let check = Call::new(checkout, settings).and(&["check-ignore", "--stdin", "-z"]);
    // That is how it ends when it ignores none of them.
    let found = names(check.input(paths).also_fine(1)).await?;
    let plain = |path: String| path.strip_prefix("./").map(str::to_owned).unwrap_or(path);
    Ok(found.into_iter().map(plain).collect())
}

async fn names(call: Call<'_>) -> Result<Vec<String>, Failure> {
    let text = call.at_most(LONGEST).run().await?.whole("ignored files")?;
    let names = text.split('\0').filter(|name| !name.is_empty());
    Ok(names.map(str::to_owned).collect())
}

/// `None` if there is nothing.
fn look(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The folders on the way to a file, with their paths from the top of the worktree.
fn folders(root: &str, steps: &[&str]) -> impl Iterator<Item = (PathBuf, String)> {
    (1..steps.len()).map(move |count| {
        let step = steps[..count].join("/");
        (Path::new(root).join(&step), step)
    })
}

/// A link in the worktree could lead the copy anywhere.
fn refuse_links(root: &str, file: &str, steps: &[&str]) -> Result<(), NotIncluded> {
    for (path, step) in folders(root, steps) {
        match look(&path)? {
            Some(found) if found.is_symlink() => return Err(link(file, step)),
            Some(found) if found.is_dir() => {}
            _ => return Ok(()),
        }
    }
    Ok(())
}

fn link(file: &str, step: String) -> NotIncluded {
    let file = file.to_owned();
    NotIncluded::Link { file, step }
}

/// Makes the folders for a file in the worktree. Returns where it goes.
fn make_way(root: &str, file: &str, steps: &[&str]) -> Result<PathBuf, NotIncluded> {
    for (path, step) in folders(root, steps) {
        let found = match look(&path)? {
            Some(found) => found,
            None => match fs::create_dir(&path) {
                Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error.into()),
                _ => fs::symlink_metadata(&path)?,
            },
        };
        if found.is_symlink() {
            return Err(link(file, step));
        }
        if !found.is_dir() {
            let file = file.to_owned();
            return Err(NotIncluded::NoFolder { file, step });
        }
    }
    Ok(Path::new(root).join(file))
}

/// Copies one file with its rights. `false` if there is something already.
fn copy(from: &Path, to: &Path, file: &str) -> Result<bool, NotIncluded> {
    if let Some(found) = look(to)? {
        // Another program may have brought the link along.
        let is_same = || fs::read_link(from).is_ok_and(|from| Some(from) == fs::read_link(to).ok());
        return match found.is_symlink() && !is_same() {
            true => Err(link(file, file.to_owned())),
            false => Ok(false),
        };
    }
    let failed = |error: io::Error| {
        let name = |path: &Path| path.display().to_string();
        let text = format!("{error}, copyfile '{}' -> '{}'", name(from), name(to));
        io::Error::new(error.kind(), text)
    };
    let write = || {
        let about = fs::metadata(from)?;
        if !about.is_file() {
            return Err(io::Error::other("operation not supported on socket"));
        }
        let mut source = fs::File::open(from)?;
        let rights = about.permissions();
        // It must be new, so that no link is followed.
        let mut new = OpenOptions::new();
        let new = new.write(true).create_new(true).mode(rights.mode());
        let mut copied = new.open(to)?;
        io::copy(&mut source, &mut copied)?;
        copied.set_permissions(rights)
    };
    write().map_err(failed)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    struct Test(TestFolder);

    impl Test {
        /// `ignored` is the `.gitignore` of both, and `files` are in the source.
        async fn new(ignored: &str, included: &str, files: &[&str]) -> Self {
            let test = Self(TestFolder::new());
            for checkout in ["source", "worktree"] {
                fs::create_dir(test.path(checkout)).unwrap();
                commands(test.path(checkout).to_str().unwrap(), &["init -q"]).await;
                test.write(&format!("{checkout}/.gitignore"), ignored);
            }
            test.write("source/.worktreeinclude", included);
            for file in files {
                test.write(&format!("source/{file}"), file);
            }
            test
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.0.join(name)
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.path(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        async fn include(&self) -> Result<Included, NotIncluded> {
            let path = |name| self.path(name).to_str().unwrap().to_owned();
            include(&path("source"), &path("worktree")).await
        }

        async fn copied(&self) -> Vec<String> {
            let mut copied = self.include().await.unwrap().copied;
            for file in &copied {
                let text = fs::read_to_string(self.path("worktree").join(file));
                assert_eq!(&text.unwrap(), file);
            }
            copied.sort();
            copied
        }

        async fn refused(&self) -> String {
            self.include().await.unwrap_err().to_string()
        }
    }

    // The cases are after those of Paseo's plugin.
    #[tokio::test]
    async fn copies_what_is_named_and_ignored() {
        let modules = "node_modules/\n.env\n";
        for (ignored, included, files, expected) in [
            (".env", "", &[".env"][..], &[][..]),
            (".env", ".env\nnotes", &[".env", "notes"], &[".env"]),
            (
                modules,
                ".env",
                &[".env", "a/b/.env", "node_modules/a/.env"],
                &[".env", "a/b/.env"],
            ),
            (
                modules,
                "**/.env",
                &[".env", "node_modules/a/.env"],
                &[".env", "node_modules/a/.env"],
            ),
            (
                modules,
                "node_modules/a/.env",
                &["node_modules/a/.env", "node_modules/b/.env"],
                &["node_modules/a/.env"],
            ),
            (
                "keys/\nbuild/",
                "keys/",
                &["keys/a", "keys/b/c", "build/d"],
                &["keys/a", "keys/b/c"],
            ),
            (
                "config/",
                "config/*.local\n!config/b.local",
                &["config/a.local", "config/b.local", "config/c"],
                &["config/a.local"],
            ),
            (".env", "new/", &["new/.env", "new/notes"], &["new/.env"]),
            (".env", "**/.env\nnew/.env", &["new/.env"], &["new/.env"]),
            (
                "*.log\n.env",
                ".env",
                &[".env", ":(a.log", ":!b.log"],
                &[".env"],
            ),
        ] {
            let test = Test::new(ignored, included, files).await;
            assert_eq!(test.copied().await, expected, "{included:?}");
        }
        let test = Test::new(".env", "", &[".env"]).await;
        fs::remove_file(test.path("source/.worktreeinclude")).unwrap();
        assert_eq!(test.include().await.unwrap(), Included::default());
    }

    #[tokio::test]
    async fn uses_the_spelling_on_the_disk() {
        let test = Test::new("Config/\n", "config/A.json", &["Config/a.json"]).await;
        for checkout in ["source", "worktree"] {
            let checkout = test.path(checkout);
            let set = ["config core.ignoreCase true"];
            commands(checkout.to_str().unwrap(), &set).await;
        }
        assert_eq!(test.copied().await, ["Config/a.json"]);
    }

    #[tokio::test]
    async fn leaves_alone_what_the_worktree_has_or_does_not_ignore() {
        let files = [".env", "a", "b"];
        let test = Test::new(".env\na\nb", ".env\na\nb", &files).await;
        test.write("worktree/.gitignore", ".env\na");
        test.write("worktree/a", "own");
        let rights = fs::Permissions::from_mode(0o600);
        fs::set_permissions(test.path("source/.env"), rights).unwrap();
        let included = test.include().await.unwrap();
        assert_eq!(included.copied, [".env"]);
        assert_eq!(included.skipped, ["a", "b"]);
        let copy = fs::metadata(test.path("worktree/.env")).unwrap();
        assert_eq!(copy.permissions().mode() & 0o777, 0o600);
        let own = fs::read_to_string(test.path("worktree/a")).unwrap();
        assert_eq!(own, "own");
    }

    #[tokio::test]
    async fn never_follows_a_link_in_the_worktree() {
        let test = Test::new("a/*\n.env", "a/*\n.env", &["a/b"]).await;
        fs::create_dir(test.path("outside")).unwrap();
        symlink(test.path("outside"), test.path("worktree/a")).unwrap();
        let text = "Refusing to copy \"a/b\": destination path component \"a\" is a symlink";
        assert_eq!(test.refused().await, text);
        assert!(!test.path("outside/b").exists());

        let test = Test::new(".env", ".env", &[".env"]).await;
        symlink(test.path("outside"), test.path("worktree/.env")).unwrap();
        let text = "Refusing to copy \".env\": destination path component \".env\" is a symlink";
        assert_eq!(test.refused().await, text);
        assert!(!test.path("outside").exists());

        // A link that is in both already is no danger.
        let test = Test::new("links", "links", &["links/file"]).await;
        fs::create_dir(test.path("worktree/links")).unwrap();
        for checkout in ["source", "worktree"] {
            symlink("file", test.path(checkout).join("links/link")).unwrap();
        }
        let included = test.include().await.unwrap();
        assert_eq!(included.copied, ["links/file"]);
        assert_eq!(included.skipped, ["links/link"]);
    }

    #[tokio::test]
    async fn says_what_cannot_be_copied() {
        let test = Test::new("a/b", "a/b", &["a/b"]).await;
        test.write("worktree/a", "a file");
        let text = "Cannot copy \"a/b\": destination path component \"a\" is not a directory";
        assert_eq!(test.refused().await, text);

        let test = Test::new("a", "a", &["b/c"]).await;
        symlink("b", test.path("source/a")).unwrap();
        assert!(test.refused().await.contains(", copyfile '"));

        let test = Test::new("a/", "a/", &["a/b"]).await;
        let nested = test.path("source/a/nested");
        fs::create_dir(&nested).unwrap();
        let all = ["init -q", "commit -q --allow-empty -m one"];
        commands(nested.to_str().unwrap(), &all).await;
        let text = "Refusing to copy \"a/nested/\": invalid relative destination path";
        assert_eq!(test.refused().await, text);
    }
}
