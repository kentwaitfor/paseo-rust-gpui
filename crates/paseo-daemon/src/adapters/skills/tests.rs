use std::fs::Permissions;
use std::os::unix::fs::{PermissionsExt, symlink};

use paseo_core::skills::State;

use super::*;
use crate::adapters::files::TestFolder;

const KIT: [&str; 3] = ["paseo", "paseo-advisor", "paseo-help"];

fn bundle(version: &str) -> Bundle {
    let skills = KIT.map(|name| {
        let files = [("SKILL.md", name), ("references/more.md", "more")];
        let files =
            files.map(|(file, text)| (file.to_owned(), format!("{text} {version}").into_bytes()));
        (name.to_owned(), BTreeMap::from(files))
    });
    Bundle::from(skills)
}

fn folders(home: &TestFolder) -> SkillFolders {
    SkillFolders::with(&home.0, bundle("1"))
}

fn custom(names: &[&str]) -> Selection {
    Selection::read(&json!({ "mode": "custom", "skills": names }))
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| format!("{error}"))
}

/// Everything below a folder, with the text of the files.
fn tree(folder: &Path) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (path, name) = (entry.path(), entry.file_name().into_string().unwrap());
        if path.is_symlink() {
            found.insert(
                name,
                format!("-> {}", fs::read_link(&path).unwrap().display()),
            );
        } else if path.is_dir() {
            let below = tree(&path).into_iter();
            found.extend(below.map(|(below, text)| (format!("{name}/{below}"), text)));
        } else {
            found.insert(name, text(&path));
        }
    }
    found
}

fn install(folders: &SkillFolders, selection: &Selection) -> Status {
    let steps = folders.status(selection).unwrap().steps;
    folders.write(&steps).unwrap();
    folders.status(selection).unwrap()
}

#[test]
fn the_daemon_brings_the_skills_of_paseo() {
    let home = TestFolder::new();
    let status = SkillFolders::new(&home.0).status(&Selection::All).unwrap();
    let names = OWN.map(|(name, _)| name);
    assert_eq!(status.available, names);
    for (name, text) in OWN {
        assert!(text.starts_with(&format!("---\nname: {name}\n")), "{name}");
    }
}

#[test]
fn skills_are_installed_for_all_agents_and_a_second_time_changes_nothing() {
    let home = TestFolder::new();
    let folders = folders(&home);
    assert_eq!(
        folders.status(&Selection::All).unwrap().state,
        State::NotInstalled
    );
    assert_eq!(install(&folders, &Selection::All).state, State::UpToDate);
    let first = tree(&home.0);
    for root in [".agents", ".claude", ".gemini/config"] {
        let skill = home.0.join(root).join("skills/paseo");
        assert_eq!(text(&skill.join("references/more.md")), "more 1");
        let list: Value = serde_json::from_str(&text(&skill.join(MANAGED))).unwrap();
        assert_eq!(list["files"]["SKILL.md"], sum(b"paseo 1"));
    }
    assert!(!home.0.join(".codex").exists());
    let everything = KIT.map(|name| Step {
        kind: Kind::Update,
        name: name.into(),
    });
    folders.write(&everything).unwrap();
    assert_eq!(tree(&home.0), first);
}

#[test]
fn an_update_keeps_the_users_files_and_drops_old_ones_of_paseo() {
    let home = TestFolder::new();
    let mut older = bundle("0");
    let old = older.get_mut("paseo").unwrap();
    for file in ["old/gone.md", "old/deep/gone.md", "edited.md"] {
        old.insert(file.into(), b"old".to_vec());
    }
    install(&SkillFolders::with(&home.0, older), &Selection::All);
    let skill = home.0.join(".claude/skills/paseo");
    put(&skill.join("edited.md"), "mine now");
    put(&skill.join("mine/note.md"), "mine");

    let folders = folders(&home);
    let status = folders.status(&Selection::All).unwrap();
    assert_eq!(status.state, State::Drift);
    assert_eq!(install(&folders, &Selection::All).state, State::UpToDate);
    assert_eq!(text(&skill.join("SKILL.md")), "paseo 1");
    assert_eq!(text(&skill.join("edited.md")), "mine now");
    assert_eq!(text(&skill.join("mine/note.md")), "mine");
    assert!(!skill.join("old").exists());
}

#[test]
fn nothing_is_written_through_links_or_out_of_the_folder_of_a_skill() {
    let home = TestFolder::new();
    let folders = folders(&home);
    let secret = home.0.join("secret.md");
    put(&secret, "secret");
    let skill = home.0.join(".agents/skills/paseo");
    fs::create_dir_all(&skill).unwrap();
    symlink(&secret, skill.join("SKILL.md")).unwrap();
    let steps = folders.status(&Selection::All).unwrap().steps;
    let error = folders.write(&steps).unwrap_err().to_string();
    let link = skill.join("SKILL.md");
    assert_eq!(
        error,
        format!("Cannot sync through symbolic link: {}", link.display())
    );
    assert_eq!(text(&secret), "secret");
    // The others are done all the same.
    assert_eq!(
        text(&home.0.join(".claude/skills/paseo/SKILL.md")),
        "paseo 1"
    );

    fs::remove_file(&link).unwrap();
    for outside in ["../../../secret.md", "/secret.md", "a/../../b"] {
        let list = json!({ "version": 1, "files": { outside: sum(b"secret") } });
        put(&skill.join(MANAGED), &list.to_string());
        let error = folders.write(&steps).unwrap_err().to_string();
        assert_eq!(
            error,
            format!("Cannot sync managed path outside skill directory: {outside}")
        );
    }
    assert_eq!(text(&secret), "secret");
}

#[test]
fn an_old_copy_for_codex_goes_and_what_the_user_wrote_there_stays() {
    let home = TestFolder::new();
    let folders = folders(&home);
    let codex = home.0.join(".codex/skills");
    for name in KIT {
        write_skill(&folders.bundle[name], &codex.join(name)).unwrap();
    }
    put(&codex.join("paseo-advisor/SKILL.md"), "mine");
    fs::remove_file(codex.join("paseo-help").join(MANAGED)).unwrap();
    let help = tree(&codex.join("paseo-help"));

    assert_eq!(install(&folders, &Selection::All).state, State::UpToDate);
    assert!(!codex.join("paseo").exists());
    let kept = tree(&codex.join("paseo-advisor"));
    assert_eq!(kept, BTreeMap::from([("SKILL.md".into(), "mine".into())]));
    assert_eq!(tree(&codex.join("paseo-help")), help);
}

#[test]
fn a_folder_that_is_a_link_to_the_shared_one_is_left_alone() {
    let home = TestFolder::new();
    let folders = folders(&home);
    install(&folders, &Selection::All);
    for link in [".codex/skills", ".gemini/config/skills"] {
        let link = home.0.join(link);
        let _ = fs::remove_dir_all(&link);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(home.0.join(".agents/skills"), &link).unwrap();
    }
    let before = tree(&home.0);
    assert_eq!(install(&folders, &Selection::All).state, State::UpToDate);
    assert_eq!(tree(&home.0), before);
}

#[test]
fn removing_all_leaves_the_skills_of_others() {
    let home = TestFolder::new();
    let folders = folders(&home);
    folders.remove_all().unwrap();
    install(&folders, &Selection::All);
    let theirs = home.0.join(".claude/skills/theirs/SKILL.md");
    put(&theirs, "theirs");
    put(&home.0.join(".codex/skills/paseo-loop/SKILL.md"), "old");
    fs::remove_dir_all(home.0.join(".gemini/config")).unwrap();
    put(&home.0.join(".gemini/config"), "a file");
    folders.remove_all().unwrap();
    assert_eq!(folders.status(&Selection::All).unwrap().installed, [""; 0]);
    assert_eq!(text(&theirs), "theirs");
}

/// What a change leaves behind if it is not cleaned up.
fn leftovers(home: &TestFolder) -> Vec<String> {
    let everything = tree(&home.0).into_keys();
    everything
        .filter(|path| path.contains(".paseo-skills-"))
        .collect()
}

#[test]
fn undoing_a_change_brings_everything_back_with_links_rights_and_times() {
    let home = TestFolder::new();
    let folders = folders(&home);
    install(&folders, &Selection::All);
    let skill = home.0.join(".claude/skills/paseo-help");
    put(&skill.join("mine.sh"), "mine");
    fs::set_permissions(skill.join("mine.sh"), Permissions::from_mode(0o500)).unwrap();
    symlink("nowhere", skill.join("link")).unwrap();
    put(&home.0.join(".claude/skills/paseo/SKILL.md"), "edited");
    let before = tree(&home.0);
    let written = |file: &str| {
        let found = fs::metadata(skill.join(file)).unwrap();
        (found.permissions().mode(), found.modified().unwrap())
    };
    let old = written("mine.sh");

    let next = custom(&["paseo"]);
    let steps = folders.status(&next).unwrap().steps;
    let change = folders.begin(&Selection::All, &next, &steps).unwrap();
    assert!(!skill.exists());
    folders.write(&steps).unwrap();
    assert_eq!(folders.status(&next).unwrap().state, State::UpToDate);
    change.roll_back().unwrap();
    assert_eq!(tree(&home.0), before);
    assert_eq!(written("mine.sh"), old);

    let change = folders.begin(&Selection::All, &next, &steps).unwrap();
    folders.write(&steps).unwrap();
    change.commit().unwrap();
    assert_eq!(leftovers(&home), [""; 0]);
    assert_eq!(folders.status(&next).unwrap().installed, ["paseo"]);
}

#[test]
fn undoing_keeps_what_others_made_in_the_meantime() {
    let home = TestFolder::new();
    let folders = folders(&home);
    install(&folders, &custom(&["paseo", "paseo-advisor"]));
    let (agents, claude) = (home.0.join(".agents/skills"), home.0.join(".claude/skills"));
    let next = custom(&["paseo", "paseo-help"]);
    let steps = folders.status(&next).unwrap().steps;
    let change = folders.begin(&Selection::All, &next, &steps).unwrap();
    folders.write(&steps).unwrap();
    // In a new skill, in one that was deleted, and one that is a file now.
    put(&agents.join("paseo-help/theirs.md"), "theirs");
    put(&agents.join("paseo-advisor/SKILL.md"), "theirs");
    put(&claude.join("paseo-advisor"), "a file");
    change.roll_back().unwrap();

    let help = tree(&agents.join("paseo-help"));
    assert_eq!(
        help,
        BTreeMap::from([("theirs.md".into(), "theirs".into())])
    );
    assert_eq!(tree(&claude.join("paseo-help")), BTreeMap::new());
    let advisor = agents.join("paseo-advisor");
    assert_eq!(text(&advisor.join("SKILL.md")), "theirs");
    assert_eq!(text(&advisor.join("references/more.md")), "more 1");
    assert_eq!(text(&claude.join("paseo-advisor")), "a file");
    // The old ones are kept next to them.
    let kept = leftovers(&home);
    let kept: Vec<_> = kept
        .iter()
        .filter(|path| path.ends_with("SKILL.md"))
        .collect();
    assert_eq!(kept.len(), 2);
    for path in kept {
        assert!(path.contains("/.paseo-skills-recovered-paseo-advisor-"));
        assert_eq!(text(&home.0.join(path)), "paseo-advisor 1");
    }
    folders.recover(&Selection::All).unwrap();
}

#[test]
fn a_change_that_broke_off_is_undone_unless_it_was_saved() {
    let next = custom(&["paseo"]);
    for (chosen, installed) in [(Selection::All, &KIT[..]), (next.clone(), &["paseo"])] {
        let home = TestFolder::new();
        let folders = folders(&home);
        install(&folders, &Selection::All);
        let steps = folders.status(&next).unwrap().steps;
        // The daemon dies here.
        drop(folders.begin(&Selection::All, &next, &steps).unwrap());
        assert_ne!(leftovers(&home), [""; 0]);
        let other = folders.recover(&custom(&[])).unwrap_err().to_string();
        assert!(other.starts_with("Cannot safely recover interrupted skills transaction at "));
        folders.recover(&chosen).unwrap();
        assert_eq!(folders.status(&chosen).unwrap().installed, installed);
        assert_eq!(leftovers(&home), [""; 0]);
    }
}

#[test]
fn a_record_that_points_elsewhere_or_is_not_paseos_is_left_alone() {
    let home = TestFolder::new();
    let folders = folders(&home);
    let precious = home.0.join("precious");
    put(&precious.join("a.md"), "precious");
    let folder = home.0.join(".agents/.paseo-skills-transaction-x");
    let own = home.0.join(".agents/skills");
    let entry = |live: &Path, backup: Option<&Path>| json!({ "livePath": live, "kind": "delete", "backupPath": backup });
    let entries = [
        entry(&precious, None),
        entry(&own.join("theirs"), None),
        entry(&own.join("paseo"), Some(&precious.join("paseo"))),
    ];
    let record = |owner: &str, entry: Value| {
        let all = json!({ "mode": "all" });
        json!({
            "owner": owner, "version": 1, "phase": "converging",
            "previousSelection": all, "nextSelection": all, "entries": [entry],
        })
    };
    let bad = entries.map(|entry| record("paseo-skills-transaction", entry));
    let other = record("somebody", entry(&own.join("paseo"), None));
    for record in bad.into_iter().chain([other]) {
        put(&folder.join("transaction.json"), &record.to_string());
        folders.recover(&Selection::All).unwrap();
        assert!(folder.exists(), "{record}");
        assert_eq!(text(&precious.join("a.md")), "precious");
    }
}

#[test]
fn a_record_of_the_original_is_understood() {
    let home = TestFolder::new();
    let folders = folders(&home);
    let previous = custom(&["paseo"]);
    install(&folders, &previous);
    let folder = home.0.join(".agents/.paseo-skills-transaction-x");
    let live = home.0.join(".codex/skills/paseo");
    put(&folder.join("backup/2/paseo/notes/a.md"), "a note");
    let record = json!({
        "owner": "paseo-skills-transaction",
        "version": 1,
        "phase": "converging",
        "previousSelection": previous,
        "nextSelection": { "mode": "all" },
        "entries": [{ "livePath": live, "kind": "update", "backupPath": "backup/2/paseo" }],
    });
    put(&folder.join("transaction.json"), &record.to_string());
    folders.recover(&previous).unwrap();
    assert_eq!(text(&live.join("notes/a.md")), "a note");
    assert_eq!(leftovers(&home), [""; 0]);
}
