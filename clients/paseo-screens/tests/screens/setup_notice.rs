//! The notice about the setup of worktrees, over the footer of the sidebar.

use std::cell::RefCell;
use std::rc::Rc;

use paseo_ui::shell::ProjectSettingsWanted;
use paseo_ui::sidebar_callout::About;

use super::*;

const LATER: Duration = Duration::from_millis(1);

fn notice() -> Name {
    names::setup_notice("repo")
}

/// `None` if the daemon can't read the file.
fn opened(has_setup: Option<bool>) -> App {
    let mut app = App::open(WIDE);
    app.asked.setup.set(has_setup);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.driver.wait(LATER);
    app
}

impl App {
    fn learn_setup(&mut self, has_setup: bool) {
        let (screens, host) = (self.screens.clone(), self.host.clone());
        self.driver.update(|_, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_setup(&host, "/", has_setup, cx);
            });
        });
        self.driver.wait(LATER);
    }
}

#[test]
fn only_a_project_without_a_setup_has_the_notice() {
    for (has_setup, is_there) in [(Some(false), true), (Some(true), false), (None, false)] {
        assert_eq!(opened(has_setup).is_there(&notice()), is_there);
    }
}

#[test]
fn a_phone_has_no_notice() {
    let mut app = App::open(PHONE);
    app.asked.setup.set(Some(false));
    app.tell(agents());
    app.settle();
    assert!(!app.is_there(&notice()));
}

#[test]
fn the_daemon_is_asked_once() {
    let mut app = opened(Some(false));
    app.driver.click(&row("two"));
    app.driver.wait(LATER);
    app.tell_while(agents(), false);
    app.tell(agents());
    assert_eq!(app.asked.setups_read.get(), 1);
    assert!(app.is_there(&notice()));
}

#[test]
fn what_the_daemon_did_not_say_is_asked_again_after_the_next_connection() {
    let mut app = App::open(WIDE);
    app.asked.setup.set(Some(false));
    app.asked.is_broken.set(true);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.driver.wait(LATER);
    app.asked.is_broken.set(false);
    app.tell(agents());
    assert_eq!(app.asked.setups_read.get(), 1);
    app.tell_while(agents(), false);
    assert!(!app.is_there(&notice()));
    app.tell(agents());
    app.driver.wait(LATER);
    assert!(app.is_there(&notice()));
}

#[test]
fn a_closed_notice_stays_away() {
    let mut app = opened(Some(false));
    app.driver.click(&About::dismiss(&notice()));
    app.driver.wait(LATER);
    assert!(!app.is_there(&notice()));
    let kept = app
        .driver
        .update(|_, cx| storage(cx).read("sidebar-callout-dismissals"));
    let wanted = r#"["worktree-setup-missing:host:repo"]"#;
    assert_eq!(kept.as_deref(), Some(wanted));
    app.driver.click(&row("two"));
    app.driver.wait(LATER);
    assert!(!app.is_there(&notice()));
}

#[test]
fn the_notice_leads_to_the_settings_and_goes_with_a_setup() {
    let mut app = opened(Some(false));
    let wanted = Rc::new(RefCell::new(vec![]));
    let heard = wanted.clone();
    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("the shell");
        cx.subscribe(&shell, move |_, wanted: &ProjectSettingsWanted, _| {
            heard.borrow_mut().push(wanted.clone());
        })
        .detach();
    });
    app.driver.click(&About::act(&notice()));
    let own = ProjectSettingsWanted {
        host: "host".into(),
        project: "repo".into(),
    };
    assert_eq!(wanted.take(), [own]);
    app.learn_setup(true);
    assert!(!app.is_there(&notice()));
    app.learn_setup(false);
    assert!(app.is_there(&notice()));
}
