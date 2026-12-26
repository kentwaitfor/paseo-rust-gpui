//! The icons of projects.

use paseo_client::prompts::base64;
use paseo_screens::{HasIcons, IconOf, ProjectIcon};
use paseo_ui::content::Picture;
use paseo_ui::project_tile::ProjectIcons;

use super::*;

const LATER: Duration = Duration::from_millis(300);
/// When a daemon that says nothing is given up.
const MUCH_LATER: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(crate) struct Given {
    has_none: Cell<bool>,
    asked: RefCell<Vec<IconOf>>,
}

impl HasIcons for Asked {
    fn project_icon(&self, of: IconOf) -> Answer<Option<ProjectIcon>> {
        self.icons.asked.borrow_mut().push(of);
        let drawing = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8"/></svg>"#;
        self.answer((!self.icons.has_none.get()).then(|| ProjectIcon {
            mime: "image/svg+xml".into(),
            data: base64(drawing),
        }))
    }
}

/// The daemon has said what it can do, and that the icon of its project has this revision.
fn told(takes_icons: Option<bool>, revision: Option<&str>) -> Told {
    let mut told = App::told(agents(), takes_icons.is_some());
    let shown = &told.directory;
    let mut project = shown.workspaces.projects().next().unwrap().clone();
    project.project_icon_revision = revision.map(Into::into);
    let workspaces = shown.workspaces.iter().cloned().collect::<Vec<_>>();
    told.directory.workspaces = Workspaces::new([project], workspaces);
    told.has_custom_icons = takes_icons;
    told
}

fn has_icon(app: &mut App) -> bool {
    app.driver.wait(LATER);
    app.driver.update(|_, cx| {
        let icons = cx.global::<ProjectIcons>();
        let by_key = icons.of_key(r#"["host","repo"]"#).is_some();
        let own = icons.of("host", "repo");
        assert_eq!(own.is_some(), by_key);
        matches!(own, Some(Picture::Ready(_)))
    })
}

fn asked(app: &App) -> Vec<IconOf> {
    app.asked.icons.asked.take()
}

fn project() -> IconOf {
    IconOf::Project("repo".into())
}

#[test]
fn an_icon_is_asked_for_once_for_each_revision() {
    let mut app = App::open(WIDE);
    app.follow(told(Some(true), Some("1")));
    assert!(has_icon(&mut app));
    app.follow(told(Some(true), Some("1")));
    app.driver.wait(LATER);
    assert_eq!(asked(&app), [project()]);

    app.asked.icons.has_none.set(true);
    app.follow(told(Some(true), Some("2")));
    assert!(!has_icon(&mut app));
    assert_eq!(asked(&app), [project()]);
}

#[test]
fn an_older_daemon_is_asked_for_the_icon_of_the_folder() {
    let mut app = App::open(WIDE);
    app.follow(told(Some(false), None));
    assert!(has_icon(&mut app));
    assert_eq!(asked(&app), [IconOf::Folder("/".into())]);
}

#[test]
fn icons_are_kept_for_the_next_start_with_their_revision() {
    for (revision, has_none) in [(Some("1"), false), (Some("1"), true), (None, false)] {
        let kept = Rc::new(Memory::default());
        let mut app = App::open_again(WIDE, &kept);
        app.asked.icons.has_none.set(has_none);
        app.follow(told(Some(true), revision));
        assert_eq!(has_icon(&mut app), !has_none);
        drop(app);

        let mut app = App::open_again(WIDE, &kept);
        app.follow(told(None, revision));
        assert_eq!(has_icon(&mut app), revision.is_some() && !has_none);
        app.follow(told(Some(true), revision));
        app.driver.wait(LATER);
        assert_eq!(asked(&app).is_empty(), revision.is_some());
    }
}

#[test]
fn a_daemon_that_fails_is_asked_again_and_then_after_the_next_connection() {
    let mut app = App::open(WIDE);
    app.asked.is_broken.set(true);
    app.follow(told(Some(true), Some("1")));
    app.driver.wait(MUCH_LATER);
    assert_eq!(asked(&app).len(), 4);
    app.asked.is_broken.set(false);
    app.follow(told(Some(true), Some("1")));
    assert!(!has_icon(&mut app));
    app.follow(told(None, Some("1")));
    app.follow(told(Some(true), Some("1")));
    assert!(has_icon(&mut app));
}

#[test]
fn a_host_takes_its_icons_with_it() {
    let kept = Rc::new(Memory::default());
    let mut app = App::open_again(WIDE, &kept);
    app.follow(told(Some(true), Some("1")));
    assert!(has_icon(&mut app));
    app.remove_host("host");
    app.driver.wait(LATER);
    let icons = app
        .driver
        .update(|_, cx| storage(cx).read_bytes("project-icon-cache"));
    let icons: Value = serde_json::from_slice(&icons.expect("it is kept")).expect("JSON");
    assert_eq!(icons, json!({ "version": 1, "entries": [] }));
}
