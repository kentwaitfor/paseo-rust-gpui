//! What an open terminal does while its font changes.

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
