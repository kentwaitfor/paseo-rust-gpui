//! The shell, used without a window.

use gpui::{Bounds, point, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, STARTUP_SPLASH};
use paseo_ui::shell::Shell;
use paseo_ui::theme::{ActiveTheme, Preference, Scheme, ThemeName, prefer};

#[test]
fn it_starts_with_the_logo_over_the_whole_window() {
    let phone = size(px(390.), px(844.));
    let mut driver = Driver::open(phone, Preference::Auto, Shell::new);
    let place = Bounds::new(point(px(0.), px(0.)), phone);
    assert_eq!(driver.find(&STARTUP_SPLASH), Some(place));
    assert_eq!(driver.find(&Name::new("welcome-screen")), None);
    let heard = driver.heard(&STARTUP_SPLASH).unwrap();
    assert_eq!(
        (&*heard.role, heard.label.as_deref()),
        ("Image", Some("Paseo"))
    );

    let desktop = size(px(1200.), px(800.));
    driver.resize(desktop);
    assert_eq!(driver.find(&STARTUP_SPLASH).unwrap().size, desktop);
}

#[test]
fn it_shows_the_theme_that_the_user_prefers() {
    let mut driver = Driver::open(size(px(800.), px(600.)), Preference::Auto, Shell::new);
    let mut scheme = |preference| {
        driver.update(|window, cx| {
            prefer(preference, window, cx);
            cx.theme().scheme
        })
    };
    assert_eq!(scheme(Preference::Always(ThemeName::Zinc)), Scheme::Dark);
    assert_eq!(scheme(Preference::Auto), Scheme::Light);
}
