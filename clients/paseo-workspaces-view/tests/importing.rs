//! The sheet for importing a session, used without a window. Places are the original's, measured in
//! its web app by `compare/importing-pictures.ts`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, Pixels, Size, Window, point, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::importing::{
    Abilities, Found, Goal, Home, Project, Provider, Question, Scope, Session, SessionKey, Target,
    Wish,
};
use paseo_workspaces_view::{ImportSession, ImportSessionEvent, names};

const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));

struct Try {
    driver: Driver,
    shell: Entity<Shell>,
    sheet: Entity<ImportSession>,
    asked: Rc<RefCell<Vec<ImportSessionEvent>>>,
}

fn session(provider: &str, handle: &str) -> Session {
    Session {
        key: key(provider, handle),
        folder: "/src/repo".into(),
        title: Some(handle.into()),
        first_prompt: Some("Prompt".into()),
        last_prompt: None,
        last_activity: Default::default(),
    }
}

fn key(provider: &str, handle: &str) -> SessionKey {
    SessionKey {
        provider: provider.into(),
        handle: handle.into(),
    }
}

fn row(handle: &str) -> Name {
    names::importing_session(&key("one", handle))
}

fn provider(id: &str) -> Provider {
    Provider {
        id: id.into(),
        label: None,
        is_enabled: true,
    }
}

impl Try {
    /// With two providers.
    fn open(window: Size<Pixels>, scope: Option<Scope>) -> Self {
        let mut shell = None;
        let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
            shell = Some(cx.entity());
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            shell
        });
        let asked = Rc::new(RefCell::new(vec![]));
        let heard = asked.clone();
        let sheet = driver.update(|window, cx| {
            let clock = |_: &gpui::App| Timestamp::UNIX_EPOCH.to_zoned(TimeZone::UTC);
            let sheet = cx.new(|cx| ImportSession::new(clock, window, cx));
            cx.subscribe(&sheet, move |_, event: &ImportSessionEvent, _| {
                heard.borrow_mut().push(event.clone());
            })
            .detach();
            sheet
        });
        let mut this = Self {
            driver,
            shell: shell.expect("it was made"),
            sheet,
            asked,
        };
        let target = Target {
            name: "here".into(),
            is_connected: true,
            can: Abilities {
                lists: true,
                searches: true,
                fills_workspaces: true,
            },
        };
        let project = Project {
            folder: "/src/repo".into(),
            name: "The repo".into(),
        };
        let folder = scope.as_ref().map(|scope| scope.folder.clone());
        this.update(|sheet, window, cx| sheet.follow(target, vec![project], window, cx));
        this.show(scope);
        let first = this.asked.take();
        assert_eq!(first, [ImportSessionEvent::FollowProviders(folder.clone())]);
        let providers = vec![provider("one"), provider("two")];
        this.update(|sheet, window, cx| sheet.show_providers(folder, providers, window, cx));
        this.settle();
        this
    }

    fn show(&mut self, scope: Option<Scope>) {
        let (shell, sheet) = (self.shell.clone(), self.sheet.clone());
        self.driver.update(|window, cx| {
            sheet.update(cx, |sheet, cx| {
                sheet.open(scope.map_or(Goal::Open, Goal::Fill), window, cx)
            });
            shell.update(cx, |shell, cx| {
                shell.open_sheet(names::IMPORTING, sheet, window, cx);
            });
        });
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn update(
        &mut self,
        change: impl FnOnce(&mut ImportSession, &mut Window, &mut Context<ImportSession>),
    ) {
        let sheet = self.sheet.clone();
        self.driver
            .update(|window, cx| sheet.update(cx, |sheet, cx| change(sheet, window, cx)));
        self.driver.wait(Duration::ZERO);
    }

    /// Answers every question so far, and gives them back.
    fn answer(
        &mut self,
        mut answer: impl FnMut(&Question) -> Result<Found, String>,
    ) -> Vec<Question> {
        let mut questions = vec![];
        for event in self.asked.take() {
            let ImportSessionEvent::Ask(question, attempt) = event else {
                panic!("{event:?}");
            };
            let answer = answer(&question);
            self.update(|sheet, window, cx| {
                sheet.answer(&question, attempt, answer, window, cx);
            });
            questions.push(question);
        }
        self.settle();
        questions
    }

    /// The first provider has these sessions, and the second one none.
    fn list(&mut self, handles: &[&str]) -> Vec<Question> {
        self.answer(|question| {
            let own = question.provider == "one";
            let handles = handles.iter().filter(|_| own);
            Ok(Found {
                sessions: handles.map(|handle| session("one", handle)).collect(),
                ..Found::default()
            })
        })
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    #[track_caller]
    fn assert_places(&mut self, places: &[(Name, [f32; 4])]) {
        for (name, [x, y, width, height]) in places {
            let found = self.driver.find(name).expect("an element");
            let place = Bounds::new(point(px(*x), px(*y)), size(px(*width), px(*height)));
            let near = |one: Pixels, two: Pixels| (one - two).abs() <= px(1.5);
            let fits = near(found.left(), place.left())
                && near(found.top(), place.top())
                && near(found.right(), place.right())
                && near(found.bottom(), place.bottom());
            assert!(fits, "{name:?} is at {found:?}, not at {place:?}");
        }
    }
}

#[test]
fn everything_is_where_the_original_has_it() {
    let mut app = Try::open(DESKTOP, None);
    app.list(&["a", "b"]);
    let first = app.driver.find(&row("a")).expect("a row");
    let top = f32::from(first.top());
    let folder = names::importing_folder(&key("one", "a"));
    app.assert_places(&[
        (names::IMPORTING_REFRESH, [800., top - 169., 26., 26.]),
        (row("a"), [337., top, 526., 74.]),
        (folder, [369., top + 52., 486., 14.]),
        (row("b"), [337., top + 78., 526., 74.]),
    ]);
    // Its width is that of its text.
    let filter = app.driver.find(&names::IMPORTING_FILTER).expect("a button");
    assert_eq!(filter.left(), px(345.));
    assert!((f32::from(filter.top()) - (top - 54.)).abs() < 1.);
}

#[test]
fn a_session_is_imported_once() {
    let mut app = Try::open(DESKTOP, None);
    app.list(&["a", "b"]);
    app.driver.click(&row("b"));
    let wish = Wish {
        session: key("one", "b"),
        folder: "/src/repo".into(),
        home: Home::OfFolder,
    };
    assert_eq!(app.asked.take(), [ImportSessionEvent::Import(wish.clone())]);
    app.driver.click(&row("a"));
    assert_eq!(app.asked.take(), []);
    app.update(ImportSession::fail);
    app.driver.click(&row("b"));
    assert_eq!(app.asked.take(), [ImportSessionEvent::Import(wish)]);
    app.update(ImportSession::succeed);
    app.settle();
    assert_eq!(app.asked.take(), [ImportSessionEvent::Closed]);
    assert!(!app.is_there(&names::IMPORTING_REFRESH));
}

#[test]
fn the_daemon_searches_once_the_user_pauses() {
    let mut app = Try::open(DESKTOP, None);
    app.list(&["a"]);
    app.driver.click(&names::IMPORTING_SEARCH);
    app.driver.type_text("so");
    app.driver.type_text("rt");
    assert_eq!(app.asked.take(), []);
    app.settle();
    let asked = app.list(&[]);
    let texts: Vec<_> = asked.iter().map(|question| &*question.text).collect();
    assert_eq!(texts, ["sort", "sort"]);
    assert!(app.is_there(&names::IMPORTING_NOTHING));

    // What was typed is gone with the sheet, and what was listed is still there.
    app.driver.press("escape");
    app.settle();
    assert_eq!(app.asked.take(), [ImportSessionEvent::Closed]);
    app.show(None);
    assert!(app.is_there(&row("a")));
}

#[test]
fn a_provider_that_fails_is_asked_again() {
    let mut app = Try::open(DESKTOP, None);
    app.answer(|question| match &*question.provider {
        "one" => Err("It is away".into()),
        _ => Ok(Found::default()),
    });
    assert!(app.is_there(&names::IMPORTING_PROBLEMS));
    app.driver.click(&names::importing_retry("one"));
    assert_eq!(app.list(&["a"]).len(), 1);
    assert!(!app.is_there(&names::IMPORTING_PROBLEMS));
    app.driver.click(&names::IMPORTING_REFRESH);
    assert_eq!(app.list(&["a"]).len(), 2);
}

#[test]
fn a_workspace_has_the_sessions_of_its_folder_first() {
    let scope = Scope {
        workspace: "w".into(),
        folder: "/src/repo".into(),
    };
    let mut app = Try::open(DESKTOP, Some(scope));
    let asked = app.list(&["a"]);
    assert!(asked.iter().all(|asked| asked.folder.is_some()));
    assert!(!app.is_there(&names::importing_folder(&key("one", "a"))));
    app.driver.click(&names::IMPORTING_SHOW_ALL);
    app.settle();
    assert!(!app.is_there(&names::IMPORTING_SHOW_ALL));
    assert_eq!(
        app.asked.take(),
        [ImportSessionEvent::FollowProviders(None)]
    );
}

#[test]
fn a_filter_shows_one_provider() {
    let mut app = Try::open(DESKTOP, None);
    app.list(&["a"]);
    app.driver.click(&names::IMPORTING_FILTER);
    app.settle();
    app.driver.press("down down enter");
    app.settle();
    assert!(!app.is_there(&row("a")));
    assert_eq!(app.asked.take(), []);
    // Escape closes the filter before the sheet.
    app.driver.click(&names::IMPORTING_FILTER);
    app.settle();
    app.driver.press("escape");
    app.settle();
    assert!(app.is_there(&names::IMPORTING_FILTER));
}

/// Then only those that are to see are drawn, but for a phone.
#[test]
fn a_long_list_scrolls_below_the_title() {
    let handles: Vec<String> = (0..60).map(|at| format!("s{at:02}")).collect();
    let handles: Vec<&str> = handles.iter().map(String::as_str).collect();
    let mut app = Try::open(DESKTOP, None);
    app.list(&handles);
    assert!(app.is_there(&row("s00")));
    assert!(!app.is_there(&row("s59")));
    assert!(!app.is_there(&names::IMPORTING_MORE));
    // Tab goes on to rows that were not drawn at first.
    let mut tabs = 0;
    while !app.driver.has_focus(&row("s20")) {
        app.driver.press("tab");
        app.settle();
        tabs += 1;
        assert!(tabs < 40);
    }
    app.driver.press("end");
    app.settle();
    assert!(app.is_there(&names::IMPORTING_MORE));
    let last = app.driver.find(&row("s59")).expect("a row");
    assert!(last.bottom() < px(720.), "{last:?}");
    app.driver.press("home");
    app.settle();
    assert!(!app.is_there(&row("s59")));

    app.driver.click(&names::IMPORTING_REFRESH);
    app.list(&handles[1..]);
    assert!(!app.is_there(&row("s00")));
    app.driver.resize(PHONE);
    app.settle();
    assert!(app.is_there(&row("s59")));
}
