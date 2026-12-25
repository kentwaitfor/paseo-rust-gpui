use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::adapters::files::TestFolder;

/// A `gh` that runs these lines of a shell script.
fn gh(folder: &TestFolder, lines: &str) -> GitHub {
    let program = folder.0.join("gh");
    std::fs::write(&program, format!("#!/bin/sh\n{lines}\n")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let program = program.to_str().unwrap().to_owned();
    GitHub::new(Launch::new("gh", Some(vec![program]), Default::default()))
}

#[tokio::test]
async fn a_host_is_a_github_only_with_a_sign_in_that_works() {
    let cases = [
        ("exit 0", Some(true)),
        (
            "[ $1 = auth ] && { echo 'no oauth token found' >&2; exit 1; }",
            Some(false),
        ),
        // An old one that cannot say whether it has a token.
        (
            "[ $1 = auth ] && { echo 'unknown command \"token\"' >&2; exit 1; }; exit 0",
            Some(true),
        ),
        (
            "[ $1 = auth ] || { echo 'HTTP 401: Bad credentials' >&2; exit 1; }",
            Some(false),
        ),
        (
            "[ $1 = auth ] || { echo 'no route to host' >&2; exit 1; }",
            None,
        ),
    ];
    for (lines, expected) in cases {
        let folder = TestFolder::new();
        let found = gh(&folder, lines).is_on("git.example.com").await;
        assert_eq!(found.ok(), expected, "{lines}");
    }
}

#[tokio::test]
async fn a_sign_in_is_not_checked_every_time() {
    let folder = TestFolder::new();
    let place = Place {
        folder: folder.0.to_str().unwrap().into(),
        host: None,
        origin: None,
    };
    let github = gh(&folder, "echo asked >> asked");
    for again in [false, false, true] {
        github.sign_in(&place, again).await.unwrap();
    }
    let asked = std::fs::read_to_string(folder.0.join("asked")).unwrap();
    assert_eq!(asked.lines().count(), 2);
}
