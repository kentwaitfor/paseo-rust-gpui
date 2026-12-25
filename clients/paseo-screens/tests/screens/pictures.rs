//! Pictures in full size over the window.

use gpui::{point, px};
use paseo_client::directory::Turn;
use paseo_composer_view::names as composer;
use paseo_ui::names as shell;
use serde_json::json;

use super::{App, Files, agent};

#[test]
fn a_large_picture_goes_with_its_chat() {
    let files = Files::new("large", &["b.png"]);
    let mut app = App::open_chat(Turn::default());
    app.drop(files.paths(&["b.png"]));
    let tray = app.driver.find(&composer::TRAY).expect("the picture");
    let picture = tray.origin + point(px(16.), tray.size.height / 2.);
    app.driver.click_at(picture);
    assert!(app.is_there(&shell::LIGHTBOX));
    app.tell(vec![
        agent("a", "one", &json!({ "title": "Other" })),
        agent("b", "one", &json!({})),
    ]);
    assert!(app.is_there(&shell::LIGHTBOX), "the chat is still there");
    app.tell(vec![agent("b", "one", &json!({}))]);
    assert!(!app.is_there(&shell::LIGHTBOX));
}
