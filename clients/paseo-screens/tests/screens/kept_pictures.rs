//! Pictures of messages that were not sent before the app closed.

use super::*;

#[test]
fn an_unsent_picture_is_there_after_a_restart() {
    let files = Files::new("kept", &["b.png"]);
    let kept = Rc::new(Memory::default());
    let open = || {
        let mut app = App::open_again(WIDE, &kept);
        app.tell(vec![agent("a", "one", &json!({}))]);
        app.driver.click(&row("one"));
        app.load("a", Status::Ready, true);
        app.asked.take();
        app
    };
    let mut app = open();
    app.driver.click(&composer::ATTACH);
    app.driver.click(&composer::ADD_PICTURE);
    app.driver.choose_files(files.paths(&["b.png"]));
    app.driver.wait(Duration::from_secs(1));

    let mut app = open();
    assert!(app.is_there(&composer::TRAY));
    app.driver.click(&composer::SEND);
    assert_eq!(app.asked.take(), ["send a:  + b.png"]);
    app.driver.wait(Duration::from_secs(1));

    let mut app = open();
    assert!(!app.is_there(&composer::TRAY), "it was sent");
}
