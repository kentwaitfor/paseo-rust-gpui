//! The cases of Paseo's `open-project-routing.test.ts`, without those for its development app.

use std::ffi::OsString;
use std::path::Path;

use paseo_second_start::{Launch, starts_alone};

/// Any folder that is there.
const FOLDER: &str = env!("CARGO_MANIFEST_DIR");

fn folder(arguments: &[&str]) -> Option<String> {
    let launch = Launch::read(arguments.iter().map(OsString::from));
    launch.folder().and_then(Path::to_str).map(str::to_owned)
}

#[test]
fn a_folder_at_the_end_is_a_project() {
    for arguments in [
        &[FOLDER][..],
        &["--open-project", FOLDER],
        &["--disable-dev-shm-usage", FOLDER],
        &["--disable-dev-shm-usage", "--open-project", FOLDER],
        &["--disable-gpu", "--ozone-platform=x11", FOLDER],
        &["--force-device-scale-factor=1.5", "--open-project", FOLDER],
        // Something around the app put its switch behind.
        &[FOLDER, "--no-sandbox"],
        &["--open-project", FOLDER, "--no-sandbox"],
        &["--", FOLDER],
    ] {
        assert_eq!(folder(arguments).as_deref(), Some(FOLDER), "{arguments:?}");
    }
}

#[test]
fn everything_else_is_none() {
    for arguments in [
        &[][..],
        &["--no-sandbox"],
        &["--no-sandbox", "daemon", "start", "--home", FOLDER],
        &["--home", FOLDER, "daemon", "start"],
        &[FOLDER, "daemon"],
        &[FOLDER, "--unknown"],
        // After this, a switch is an argument like any other.
        &["--", FOLDER, "--no-sandbox"],
        &["src"],
        &["/this/folder/is/not/there"],
        &[concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")],
    ] {
        assert_eq!(folder(arguments), None, "{arguments:?}");
    }
}

#[test]
fn a_variable_lets_every_start_be_an_app_of_its_own() {
    assert!(starts_alone(Some("1")));
    assert!(!starts_alone(None) && !starts_alone(Some("true")) && !starts_alone(Some("")));
}
