//! Asks for the page of a branch or a file, which has to be the one that Paseo's app opens.
//!
//! `clients/compare/record-pages.mjs` made the stories. `PASEO_STORIES` names a file with others.

use paseo_client::checkouts::{CheckoutStatus, Git};
use paseo_references::{Page, Place, page};
use serde_json::Value;

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn compare(story: &Value) {
    let status = &story["status"];
    let git = Git {
        root: text(&status["repoRoot"]).unwrap(),
        main_root: None,
        is_paseo_worktree: false,
        branch: text(&status["currentBranch"]),
        is_dirty: false,
        base: None,
        base_branch: None,
        comparison_base: None,
        default_base: None,
        ahead_behind: None,
        upstream: None,
        upstream_state: None,
        ahead_of_upstream: None,
        behind_upstream: None,
        pull_remote: None,
        push_remote: None,
        first_push_remote: None,
        path_in_root: status.get("worktreeRelativeCwd").map(text),
        remote_url: text(&status["remoteUrl"]),
    };
    let web = status.get("forgeWeb");
    let status = CheckoutStatus {
        folder: String::new(),
        git: status["isGit"].as_bool().unwrap().then_some(git),
        has_remote: true,
        forge_web: web.map(|web| serde_json::from_value(web.clone()).unwrap()),
        error: None,
    };
    let line = |name| serde_json::from_value(story["file"][name].clone()).unwrap();
    let file = text(&story["file"]["path"]).map(|path| Place {
        path,
        first_line: line("lineStart"),
        last_line: line("lineEnd"),
    });
    let forge = text(&story["forge"]);
    let workspace = story["workspace"].as_str().unwrap();
    let expected = text(&story["is"]["url"]).map(|address| Page {
        forge: text(&story["is"]["forge"]).unwrap(),
        address,
    });
    let own = page(&status, forge.as_deref(), workspace, file.as_ref());
    assert_eq!(own, expected, "{story:#}");
}

#[test]
fn it_opens_the_page_that_the_original_does() {
    let other = std::env::var("PASEO_STORIES").ok();
    let other = other.map(|file| std::fs::read_to_string(file).unwrap());
    let stories = other
        .as_deref()
        .unwrap_or(include_str!("original-pages.jsonl"));
    for story in stories.lines() {
        compare(&serde_json::from_str(story).unwrap());
    }
}
