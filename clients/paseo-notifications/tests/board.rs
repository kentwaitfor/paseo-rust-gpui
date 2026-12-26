//! What the recorded stories of the original do not cover, because the system decides it there.

use std::num::NonZeroUsize;

use paseo_notifications::testing::FakeSystem;
use paseo_notifications::{
    Board, Destination, Notice, NoticeId, Permission, Place, Sent, Shown, TabSign,
};

const DESKTOP: Place = Place::Desktop { plays_sound: true };

fn notice(title: &str) -> Notice {
    Notice {
        title: title.into(),
        body: "Done".into(),
        opens: Some(Destination::Host { host: "h".into() }),
    }
}

#[test]
fn a_desktop_app_asks_right_away_and_a_browser_with_the_first_notice() {
    let mut board = Board::new(FakeSystem::new(Permission::Open), DESKTOP);
    assert_eq!(board.system().asked, 1);
    assert_eq!(board.tell(notice("one")), Sent::Waits);
    board.system_mut().permission = Permission::Granted;
    // The answer is on its way, and this one does not wait for it.
    assert_eq!(board.tell(notice("two")), Sent::Shown);
    board.answered(true);
    let titles = board.system().shown.iter().map(|(_, shown)| &*shown.title);
    assert_eq!(titles.collect::<Vec<_>>(), ["two", "one"]);
    assert_eq!(board.system().asked, 1);

    let mut board = Board::new(FakeSystem::new(Permission::Open), Place::Browser);
    assert_eq!(board.system().asked, 0);
    assert_eq!(board.tell(notice("one")), Sent::Waits);
    assert_eq!(board.system().asked, 1);
}

#[test]
fn a_try_says_when_nothing_came() {
    let mut board = Board::new(FakeSystem::new(Permission::Denied), DESKTOP);
    let sent = board.tell(Notice::for_trying());
    let failure = "Notification was not delivered. Check System Settings > Notifications.";
    assert_eq!(sent.failure(), Some(failure));
    board.system_mut().permission = Permission::Granted;
    board.place = Place::Desktop { plays_sound: false };
    assert_eq!(board.tell(Notice::for_trying()).failure(), None);
    let shown = Shown {
        title: "Paseo notification test".into(),
        body: Some("If you can see this, desktop notifications work.".into()),
        is_silent: true,
    };
    assert_eq!(board.system().shown, [(NoticeId(0), shown)]);
}

#[test]
fn a_notice_that_went_away_opens_nothing() {
    let mut board = Board::new(FakeSystem::new(Permission::Granted), DESKTOP);
    assert!(board.can_open().is_empty());
    let _ = board.tell(notice("one"));
    let host = Destination::Host { host: "h".into() };
    assert_eq!(board.clicked(NoticeId(0)), Some(host));
    board.closed(NoticeId(0));
    assert_eq!(board.clicked(NoticeId(0)), None);
}

#[test]
fn the_icon_gets_a_number_only_if_it_is_another_one() {
    let mut board = Board::new(FakeSystem::new(Permission::Granted), DESKTOP);
    let two = NonZeroUsize::new(2);
    for number in [None, two, two, None, None] {
        board.count(number);
    }
    assert_eq!(board.system().numbers, [two, None]);
}

#[test]
fn a_browsers_tab_has_a_picture_for_each_sign() {
    assert_eq!(TabSign::Nothing.picture(true), "favicon-dark.png");
    assert_eq!(TabSign::Running.picture(false), "favicon-light-running.png");
}
