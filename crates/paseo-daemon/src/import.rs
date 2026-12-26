//! `paseo-daemon import`: copies projects and chats from Paseo into this daemon's own data folder.
//!
//! It never changes Paseo's folder. Even opening Paseo's database to read it could leave files there, so everything is
//! copied first, and only the copies are opened.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, bail, ensure};
use paseo_core::workspaces::Workspaces;
use paseo_core::workspaces::labels::Label;

use crate::adapters::files::{private_folder, same_file};
use crate::adapters::lock_file::LockFile;
use crate::adapters::registry::Registry;
use crate::adapters::storage::{Moved, Records, Storage};
use crate::config::Places;

/// The first option when this program copies instead of serving.
pub const COMMAND: &str = "import";

const USAGE: &str = "usage: paseo-daemon import [--from <data folder of Paseo>]";
/// Inside the data folder, and only there while it copies.
const DRAFTS: &str = "importing";
const DATABASE: &str = "paseo.db";

pub fn run(arguments: impl Iterator<Item = OsString>) -> ExitCode {
    match import(arguments, &mut io::stdin().lock(), &mut io::stdout()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            // Nobody has to listen.
            let _ = writeln!(io::stderr(), "Error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// `false` if the user did not want it.
fn import(
    mut arguments: impl Iterator<Item = OsString>,
    answers: &mut impl BufRead,
    out: &mut impl Write,
) -> anyhow::Result<bool> {
    let places = Places::find(|name| std::env::var(name).ok())?;
    let from = match arguments.next() {
        None => places.user_home.join(".paseo"),
        Some(option) if option == "--from" => PathBuf::from(arguments.next().context(USAGE)?),
        Some(_) => bail!(USAGE),
    };
    ensure!(arguments.next().is_none(), USAGE);
    copy(&from, &places.home, answers, out)
}

fn copy(
    from: &Path,
    to: &Path,
    answers: &mut impl BufRead,
    out: &mut impl Write,
) -> anyhow::Result<bool> {
    // Paseo saved its paths as it was told its folder.
    let named = &std::path::absolute(from)?;
    let from = &fs::canonicalize(from)
        .with_context(|| format!("there is no Paseo data in {}", from.display()))?;
    ensure!(
        Registry::new(from).is_complete(),
        "there is no Paseo data in {}",
        from.display()
    );
    ensure!(
        !same_file(from, &fs::canonicalize(to).unwrap_or_else(|_| to.into())),
        "Paseo and the port must have different data folders, but both have {}. Set PASEO_HOME to the folder of the port",
        from.display()
    );
    check_stopped(from, "Paseo")?;
    check_stopped(to, "The port")?;
    out.write_all(warning(from, to).as_bytes())?;
    out.flush()?;
    let mut answer = String::new();
    answers.read_line(&mut answer)?;
    if !answer.trim().eq_ignore_ascii_case("yes") {
        writeln!(out, "\nNothing was copied.")?;
        return Ok(false);
    }
    private_folder(to)?;
    // The port cannot start before this ends.
    let host = rustix::system::uname();
    let _lock = LockFile::acquire(to, &host.nodename().to_string_lossy(), false)?;
    let drafts = Drafts::new(to.join(DRAFTS))?;
    drafts.fill(from)?;
    // It could have changed something meanwhile.
    check_stopped(from, "Paseo")?;
    let copied = take([from, named], &drafts, to)?;
    writeln!(out, "\n{copied}")?;
    Ok(true)
}

fn check_stopped(home: &Path, name: &str) -> anyhow::Result<()> {
    match LockFile::user_of(home)? {
        Some(pid) => bail!("{name} is running (PID {pid}). Stop it, and then do this again"),
        None => Ok(()),
    }
}

/// In Simplified Technical English.
fn warning(from: &Path, to: &Path) -> String {
    format!(
        "\
COPY PROJECTS AND CHATS FROM PASEO TO THE PORT

  From: {}
  To:   {}

WARNING: A COPIED WORKSPACE USES THE SAME CODE FOLDER AS PASEO.
If you archive it in one app, that app can delete the folder.
Then the two apps lose the folder, and all work that is not in Git.

Before you continue:
  ✓ Commit your work in Git.
  ✓ Stop Paseo and the port.

This command copies your projects, workspaces and chats.
It does not copy settings, schedules, passwords, paired devices or queued messages.
It does not change the data of Paseo.

Type yes to start the copy. Type no to stop: ",
        from.display(),
        to.display()
    )
}

/// Copies that nobody else uses. They are deleted at the end.
struct Drafts(PathBuf);

impl Drafts {
    fn new(folder: PathBuf) -> io::Result<Self> {
        // An import that was killed left them.
        match fs::remove_dir_all(&folder) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        private_folder(&folder)?;
        Ok(Self(folder))
    }

    fn fill(&self, from: &Path) -> anyhow::Result<()> {
        // The second one has the changes that are not in the first one yet.
        for name in ["projects", "agents", DATABASE, "paseo.db-wal"] {
            let source = from.join(name);
            copy_all(&source, &self.0.join(name))
                .with_context(|| format!("cannot copy {}", source.display()))?;
        }
        Ok(())
    }
}

impl Drop for Drafts {
    fn drop(&mut self) {
        // The next import tries again.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Copies a file or a folder, if it is there. Links are left out, because they can lead anywhere.
fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    let about = match fs::symlink_metadata(from) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        about => about?,
    };
    if about.is_dir() {
        private_folder(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_all(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if about.is_file() {
        fs::copy(from, to)?;
        fs::set_permissions(to, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Puts everything in a folder that is not in the other one yet there, each in one step.
fn add_new(from: &Path, to: &Path, drafts: &Path) -> io::Result<()> {
    let entries = match fs::read_dir(from) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    private_folder(to)?;
    for entry in entries {
        let entry = entry?;
        let place = to.join(entry.file_name());
        if fs::symlink_metadata(&place).is_ok() || entry.file_type()?.is_symlink() {
            continue;
        }
        let draft = drafts.join("next");
        copy_all(&entry.path(), &draft)?;
        fs::rename(&draft, &place)?;
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct Copied {
    projects: usize,
    workspaces: usize,
    chats: usize,
    unread: usize,
}

impl std::fmt::Display for Copied {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            projects,
            workspaces,
            chats,
            unread,
        } = self;
        writeln!(out, "The copy is complete.")?;
        writeln!(out, "  ✓ New projects: {projects}")?;
        writeln!(out, "  ✓ New workspaces: {workspaces}")?;
        write!(out, "  ✓ New chats: {chats}")?;
        if *unread > 0 {
            write!(out, "\n  ! Chats that cannot be read: {unread}")?;
        }
        Ok(())
    }
}

/// Adds what is new. `from` is the same folder without links and as the user named it. The projects and workspaces come last, so that an import that stops in between can be done again.
fn take(from: [&Path; 2], drafts: &Drafts, to: &Path) -> anyhow::Result<Copied> {
    let storage = Storage::open(to)?;
    let known = storage
        .records
        .load()
        .context("cannot read the chats of the port")?;
    let known: HashSet<_> = known.into_iter().map(|agent| agent.id).collect();
    let records = Records::new(drafts.0.join("agents"));
    let mut agents = records.load().context("cannot read the chats of Paseo")?;
    let unread = count_records(&drafts.0.join("agents"))? - records.count_read();
    agents.retain(|agent| !known.contains(&agent.id));
    // Read before anything is saved, so that a damaged file changes nothing.
    let theirs = Registry::new(&drafts.0);
    let (others, their_labels) = read(&theirs)?;
    let ours = Registry::new(to);
    let (mut next, labels) = read(&ours)?;

    let places = from.map(|from| from.join("uploads"));
    let uploads = Moved {
        from: places.each_ref().map(PathBuf::as_path),
        to: &to.join("uploads"),
    };
    add_new(uploads.from[0], uploads.to, &drafts.0).context("cannot copy the uploads")?;
    let ids: Vec<_> = agents.iter().map(|agent| &*agent.id).collect();
    let database = drafts.0.join(DATABASE);
    storage
        .conversations
        .copy_from(&database, &ids, &uploads)
        .context("cannot copy the chats")?;
    for agent in &agents {
        records
            .give(agent, &storage.records)
            .with_context(|| format!("cannot copy the chat {}", agent.id))?;
    }
    let icons = "projects/icons";
    add_new(&drafts.0.join(icons), &to.join(icons), &drafts.0).context("cannot copy the icons")?;
    let taken = next.take(others);
    ours.save(&next)?;
    let mut all = labels.clone();
    all.extend(
        their_labels
            .into_iter()
            .filter(|label| labels.iter().all(|known| known.name != label.name)),
    );
    if all != labels {
        ours.save_labels((&labels, &all), &next, &next)?;
    }
    Ok(Copied {
        projects: taken.projects.len(),
        workspaces: taken.workspaces,
        chats: agents.len(),
        unread,
    })
}

fn read(registry: &Registry) -> anyhow::Result<(Workspaces, Vec<Label>)> {
    let mut known = registry.load()?;
    let labels = registry.load_labels(&mut known)?;
    Ok((known, labels))
}

/// The files that should each have an agent, where [`Records::load`] looks for them.
fn count_records(folder: &Path) -> io::Result<usize> {
    let mut count = 0;
    let mut folders = vec![(folder.to_owned(), true)];
    while let Some((folder, is_top)) = folders.pop() {
        let entries = match fs::read_dir(&folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            entries => entries?,
        };
        for entry in entries {
            let path = entry?.path();
            if path.is_dir() {
                if is_top {
                    folders.push((path, false));
                }
            } else if path.extension().is_some_and(|kind| kind == "json") {
                count += 1;
            }
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use paseo_core::timeline::{Entry, Item};
    use serde_json::{Value, json};

    use super::*;
    use crate::adapters::files::TestFolder;

    /// A made-up data folder with one chat, whose first message has a picture.
    fn home(folder: &TestFolder, name: &str, agent: &str, status: &str) -> PathBuf {
        let home = folder.0.join(name);
        fs::create_dir_all(home.join("projects/icons")).unwrap();
        fs::create_dir_all(home.join("agents/a")).unwrap();
        fs::create_dir_all(home.join("uploads").join(agent)).unwrap();
        let picture = home.join("uploads").join(agent).join("a.png");
        fs::write(&picture, agent).unwrap();
        fs::write(home.join("projects/icons").join(agent), agent).unwrap();
        let project = json!([{
            "projectId": format!("p-{agent}"), "rootPath": format!("/{agent}"), "kind": "git", "displayName": agent,
            "createdAt": "t", "updatedAt": "t", "archivedAt": null, "newer": 1,
        }]);
        let workspace = json!([{
            "workspaceId": format!("w-{agent}"), "projectId": format!("p-{agent}"), "cwd": "/a",
            "kind": "directory", "displayName": "a", "createdAt": "t", "updatedAt": "t",
            "archivedAt": null, "labels": [agent],
        }]);
        let label = json!([{ "name": agent, "color": "red" }]);
        let record = json!({
            "id": agent, "provider": "p", "cwd": "/a", "workspaceId": format!("w-{agent}"),
            "createdAt": "t", "updatedAt": "t", "lastStatus": status, "resumeOnStartup": true, "newer": 1,
        });
        for (name, value) in [
            ("projects/projects.json", project),
            ("projects/workspaces.v2.json", workspace),
            ("projects/workspace-labels.json", label),
            (&format!("agents/a/{agent}.json"), record),
        ] {
            fs::write(home.join(name), value.to_string()).unwrap();
        }
        let storage = Storage::open(&home).unwrap();
        let path = picture.to_str().unwrap();
        let mut history = storage.conversations.create(agent, "p", "e").unwrap();
        let said = format!("not moved: \"path\":\"{path}\"");
        let item = json!({ "type": "user_message", "text": said, "messageId": "m", "images": [{ "path": path }] });
        let item: Item = serde_json::from_value(item).unwrap();
        let rows = vec![(item, "2026-01-01T00:00:00.000Z".to_owned())];
        let conversations = &storage.conversations;
        conversations
            .add_all(agent, &mut history, "p", rows)
            .unwrap();
        home
    }

    fn give(from: &Path, to: &Path, answer: &str) -> anyhow::Result<String> {
        let mut out = vec![];
        copy(from, to, &mut answer.as_bytes(), &mut out)?;
        Ok(String::from_utf8(out)?)
    }

    fn json_at(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn copies_beside_what_is_there_and_only_once() {
        let folder = TestFolder::new();
        let from = home(&folder, "paseo", "theirs", "running");
        let to = home(&folder, "port", "ours", "idle");
        fs::write(from.join("agents/a/bad.json"), "{").unwrap();
        fs::write(from.join("config.json"), "{}").unwrap();
        let said = give(&from, &to, " YES \n").unwrap();
        for line in [
            "New projects: 1",
            "New workspaces: 1",
            "New chats: 1",
            "Chats that cannot be read: 1",
        ] {
            assert!(said.contains(line), "{said}");
        }
        assert!(!to.join("config.json").exists() && !to.join(DRAFTS).exists());
        assert!(!to.join("paseo.pid").exists());
        assert!(to.join("projects/icons/theirs").exists());

        let record = json_at(&to.join("agents/a/theirs.json"));
        let seen = ["lastStatus", "resumeOnStartup", "newer"].map(|name| &record[name]);
        assert_eq!(seen, [&json!("closed"), &json!(false), &json!(1)]);
        assert_eq!(
            json_at(&from.join("agents/a/theirs.json"))["lastStatus"],
            "running"
        );
        let (known, labels) = read(&Registry::new(&to)).unwrap();
        assert_eq!((known.projects.len(), known.workspaces.len()), (2, 2));
        let labels: Vec<_> = labels.iter().map(|label| &*label.name).collect();
        assert_eq!(labels, ["ours", "theirs"]);

        let storage = Storage::open(&to).unwrap();
        for (agent, was) in [("ours", &to), ("theirs", &from)] {
            let history = storage.conversations.load(agent, "p").unwrap().unwrap();
            let entries: Vec<Entry> = history.latest(10).unwrap();
            let item = json!(entries[0].item);
            let at = |home: &Path| home.join("uploads").join(agent).join("a.png");
            assert_eq!(item["images"][0]["path"], json!(at(&to)));
            assert!(at(&to).exists());
            let text = item["text"].as_str().unwrap();
            assert!(text.contains(was.to_str().unwrap()), "{text}");
        }
        drop(storage);
        let again = give(&from, &to, "yes").unwrap();
        assert!(again.contains("New chats: 0") && again.contains("New projects: 0"));
    }

    #[test]
    fn finds_the_pictures_when_the_folder_is_a_link() {
        let folder = TestFolder::new();
        let real = folder.0.join("real");
        let linked = folder.0.join("linked");
        fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &linked).unwrap();
        let (linked, real) = (
            TestFolder(linked),
            TestFolder(fs::canonicalize(&real).unwrap()),
        );
        home(&linked, "one", "one", "idle");
        home(&real, "two", "two", "idle");
        // Both were given through the link, but Paseo knew only the first one like that.
        for name in ["one", "two"] {
            let to = folder.0.join(format!("port-{name}"));
            give(&linked.0.join(name), &to, "yes").unwrap();
            let storage = Storage::open(&to).unwrap();
            let history = storage.conversations.load(name, "p").unwrap().unwrap();
            let entries: Vec<Entry> = history.latest(10).unwrap();
            let picture = to.join("uploads").join(name).join("a.png");
            assert_eq!(json!(entries[0].item)["images"][0]["path"], json!(picture));
            assert!(picture.exists());
        }
    }

    #[test]
    fn does_nothing_without_a_yes_or_with_a_wrong_folder() {
        let folder = TestFolder::new();
        let from = home(&folder, "paseo", "theirs", "idle");
        let to = folder.0.join("port");
        for answer in ["", "no\n", "y\n", "yes please\n"] {
            assert!(
                give(&from, &to, answer)
                    .unwrap()
                    .ends_with("Nothing was copied.\n")
            );
        }
        let failed = |from: &Path, to: &Path| give(from, to, "yes").unwrap_err().to_string();
        assert!(failed(&folder.0, &to).contains("there is no Paseo data"));
        assert!(failed(&folder.0.join("none"), &to).contains("there is no Paseo data"));
        assert!(failed(&from, &from).contains("must have different data folders"));
        assert!(!to.exists());
        let lock = LockFile::acquire(&from, "h", false).unwrap();
        assert!(failed(&from, &to).starts_with("Paseo is running"));
        drop(lock);
        fs::create_dir(&to).unwrap();
        let _lock = LockFile::acquire(&to, "h", false).unwrap();
        assert!(failed(&from, &to).starts_with("The port is running"));
    }
}
