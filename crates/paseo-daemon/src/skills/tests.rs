use std::fs;
use std::path::Path;

use paseo_core::skills::State;
use serde_json::{Value, json};

use super::*;
use crate::adapters::files::TestFolder;

fn custom(names: &[&str]) -> Selection {
    Selection::read(&json!({ "mode": "custom", "skills": names }))
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

struct Setting {
    home: TestFolder,
    settings: Arc<Settings>,
    skills: Skills,
}

impl Setting {
    fn new() -> Self {
        let home = TestFolder::new();
        let file = home.0.join("config.json");
        Self {
            settings: Arc::new(Settings::new(file, &Value::Null, String::new(), vec![])),
            skills: Skills::new(SkillFolders::new(&home.0)),
            home,
        }
    }

    fn saved(&self) -> Value {
        let text = fs::read_to_string(self.home.0.join("config.json")).unwrap_or_default();
        let file: Value = serde_json::from_str(&text).unwrap_or_default();
        file["agents"]["skills"]["selection"].clone()
    }

    fn installed(&self, root: &str) -> Vec<String> {
        let found = fs::read_dir(self.home.0.join(root)).into_iter().flatten();
        let names = found.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    }

    async fn save(&self, next: Selection, confirmed: &[&str]) -> Result<Saved, NotDone> {
        self.skills
            .save(&self.settings, next, names(confirmed))
            .await
    }
}

#[tokio::test]
async fn a_selection_is_saved_once_the_folders_match_it() {
    let setting = Setting::new();
    let next = custom(&["paseo", "paseo-help"]);
    let saved = setting.save(next.clone(), &[]).await.unwrap();
    let Saved::Done { snapshot, is_new } = saved else {
        panic!("{saved:?}")
    };
    assert_eq!((snapshot.status.state, is_new), (State::UpToDate, true));
    assert_eq!(snapshot.selection, next);
    assert_eq!(
        setting.saved(),
        json!({ "mode": "custom", "skills": ["paseo", "paseo-help"] })
    );
    for root in [".agents/skills", ".claude/skills", ".gemini/config/skills"] {
        assert_eq!(setting.installed(root), ["paseo", "paseo-help"]);
    }
    let again = setting.save(next, &[]).await.unwrap();
    assert!(matches!(again, Saved::Done { is_new: false, .. }));
}

#[tokio::test]
async fn nothing_is_deleted_that_the_user_did_not_confirm() {
    let setting = Setting::new();
    setting
        .save(custom(&["paseo", "paseo-help"]), &[])
        .await
        .unwrap();
    let next = custom(&["paseo"]);
    for confirmed in [&[][..], &["paseo"]] {
        let saved = setting.save(next.clone(), confirmed).await.unwrap();
        let Saved::Unconfirmed { snapshot, removals } = saved else {
            panic!("{saved:?}")
        };
        assert_eq!(removals, ["paseo-help"]);
        assert_eq!(snapshot.selection, custom(&["paseo", "paseo-help"]));
        assert_eq!(snapshot.status.state, State::UpToDate);
    }
    let saved = setting.save(next, &["paseo-help"]).await.unwrap();
    assert!(matches!(saved, Saved::Done { .. }));
    assert_eq!(setting.installed(".claude/skills"), ["paseo"]);
}

#[tokio::test]
async fn repairing_deletes_nothing_and_uninstalling_keeps_the_selection() {
    let setting = Setting::new();
    let next = custom(&["paseo"]);
    setting.save(next.clone(), &[]).await.unwrap();
    let retired = setting.home.0.join(".claude/skills/paseo-loop");
    fs::create_dir(&retired).unwrap();
    fs::remove_dir_all(setting.home.0.join(".agents/skills")).unwrap();
    let repaired = setting.skills.repair(&setting.settings).await.unwrap();
    assert_eq!(repaired.status.removals(), ["paseo-loop"]);
    assert_eq!(setting.installed(".agents/skills"), ["paseo"]);
    assert!(retired.exists());

    let gone = setting.skills.uninstall(&setting.settings).await.unwrap();
    assert_eq!(gone.status.state, State::NotInstalled);
    assert_eq!(gone.selection, next);
    assert_eq!(setting.installed(".claude/skills"), [""; 0]);
    let status = setting.skills.status(&setting.settings).await.unwrap();
    assert_eq!(status, gone);
}

#[tokio::test]
async fn a_change_that_fails_leaves_everything_as_it_was() {
    let setting = Setting::new();
    // A file where a folder has to be.
    fs::write(setting.home.0.join(".gemini"), "a file").unwrap();
    let error = setting.save(Selection::All, &[]).await.unwrap_err();
    assert!(error.to_string().contains("ENOTDIR"), "{error}");
    assert_eq!(setting.saved(), Value::Null);
    let status = setting.skills.status(&setting.settings).await.unwrap();
    assert_eq!(status.status.installed, [""; 0]);
    let left = |root: &str| setting.installed(root).len();
    assert_eq!((left(".agents"), left(".agents/skills")), (1, 0));

    fs::remove_file(setting.home.0.join(".gemini")).unwrap();
    setting.save(Selection::All, &[]).await.unwrap();
    // The settings cannot be saved.
    let file = setting.home.0.join("config.json");
    fs::write(&file, "{ damaged").unwrap();
    let all = setting.installed(".claude/skills");
    let confirmed: Vec<_> = all.iter().map(String::as_str).collect();
    let failed = setting.save(custom(&[]), &confirmed).await;
    assert!(matches!(failed, Err(NotDone::Settings(_))));
    assert_eq!(setting.installed(".claude/skills"), all);
    assert_eq!(setting.settings.skills(), Some(Selection::All));
}

#[tokio::test]
async fn the_choice_of_an_older_app_counts_only_if_there_is_none() {
    let setting = Setting::new();
    let import = |selection| setting.skills.import(&setting.settings, selection);
    let first = custom(&["paseo"]);
    let imported = import(first.clone()).await.unwrap();
    assert_eq!(imported, (true, first.clone()));
    let again = import(Selection::All).await.unwrap();
    assert_eq!(again, (false, first));
    assert!(!Path::new(&setting.home.0.join(".agents")).exists());
}

#[tokio::test]
async fn changes_at_the_same_time_follow_each_other() {
    let setting = Setting::new();
    let (first, second) = (custom(&["paseo"]), custom(&["paseo", "paseo-help"]));
    let (first, second) = tokio::join!(setting.save(first, &[]), setting.save(second, &[]));
    assert!(matches!(first.unwrap(), Saved::Done { .. }));
    assert!(matches!(second.unwrap(), Saved::Done { .. }));
    assert_eq!(setting.installed(".claude/skills"), ["paseo", "paseo-help"]);
    assert_eq!(
        setting.settings.skills(),
        Some(custom(&["paseo", "paseo-help"]))
    );
}

#[tokio::test]
async fn a_start_repairs_skills_but_installs_no_first_one() {
    let setting = Setting::new();
    let start = || setting.skills.repair_installed(&setting.settings);
    let first = start().await.unwrap();
    assert_eq!(first.status.state, State::NotInstalled);
    assert_eq!(setting.installed(".agents"), [""; 0]);
    let skill = setting.home.0.join(".claude/skills/paseo");
    fs::create_dir_all(&skill).unwrap();
    let repaired = start().await.unwrap();
    assert_eq!(repaired.status.state, State::UpToDate);
    assert_eq!(setting.installed(".agents/skills").len(), 6);
    assert!(skill.join("SKILL.md").exists());
}
