//! What Paseo's own tests see of a terminal while the window, its tab or its font change.

use paseo_ui::font;
use paseo_ui::theme::{FontSizes, set_font_sizes};

use super::*;

fn pause(app: &mut App) {
    app.driver.wait(Duration::from_millis(150));
}

fn sizes(app: &App) -> Vec<String> {
    let mut told = app.asked.take();
    told.retain(|told| told.starts_with("resize"));
    told
}

fn title(app: &mut App) -> Option<String> {
    app.driver.heard(&terminal("t"))?.label
}

#[test]
fn a_terminal_that_opens_behind_another_app_claims_its_size_later() {
    let mut app = with_terminals(&["t"]);
    app.show("t", granted("t"));
    app.driver.use_app(false);
    app.asked.take();
    app.list("one", &["t", "u"]);
    app.driver.click(&terminal("u"));
    app.driver.wait(Duration::from_millis(2500));
    app.show("u", granted("u"));
    assert_eq!(sizes(&app), [""; 0]);

    app.driver.use_app(true);
    pause(&mut app);
    assert_eq!(sizes(&app), ["resize u Claim"]);
}

#[test]
fn a_terminal_stays_attached_while_the_user_is_in_another_app() {
    let mut app = with_terminals(&["t"]);
    app.show("t", granted("t"));
    for is_used in [false, true] {
        app.driver.use_app(is_used);
        pause(&mut app);
        assert_eq!(app.attached(), ["t"]);
    }
    assert!(!app.asked.take().contains(&"attach t".into()));
}

#[test]
fn a_terminal_never_has_another_title_before_its_own() {
    let kept = panes::kept(
        &[panes::tab("terminal", "t")],
        &[panes::tab("terminal", "u")],
    );
    let mut app = App::open_again(WIDE, &kept);
    app.tell(vec![]);
    app.driver.click(&row("one"));
    assert_eq!(title(&mut app).as_deref(), Some("Loading..."));
    app.list("one", &["t", "u"]);
    let own = title(&mut app);
    assert!(
        own.as_ref()
            .is_some_and(|own| !own.starts_with("Loading") && own != "Terminal")
    );

    app.driver.click(&row("two"));
    app.driver.click(&row("one"));
    assert_eq!(title(&mut app), own);
}

#[test]
fn a_change_of_the_font_reaches_a_terminal_that_is_open() {
    let mut app = with_terminals(&["t"]);
    app.show("t", granted("t"));
    app.driver
        .update(|_, cx| set_font_sizes(FontSizes::new(14, 15, 20), cx));
    pause(&mut app);
    assert_eq!(sizes(&app), ["resize t Update"]);

    // The font of the interface is not for a terminal.
    let chosen = |app: &mut App, interface: &str, code: &str| {
        let list = |name: &str| vec![name.to_owned()];
        app.driver.update(|_, cx| {
            font::choose(&list(interface), &list(code), cx);
            font::chosen_code(cx)
        })
    };
    assert!(chosen(&mut app, "system-ui", "no such font").is_empty());
    assert_eq!(chosen(&mut app, "system-ui", "monospace").len(), 1);
}
