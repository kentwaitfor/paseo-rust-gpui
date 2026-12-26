//! Looks for files while a daemon answers.

use paseo_files::{Found, Kind, Link, Matches, Preferences, Search};

fn found(paths: &[&str]) -> Vec<Found> {
    let found = paths.iter().map(|path| Found {
        path: (*path).into(),
        kind: Kind::File,
    });
    found.collect()
}

fn paths(search: &Search, shows_hidden: bool) -> Option<Vec<&str>> {
    let preferences = Preferences {
        shows_hidden,
        ..Preferences::default()
    };
    match search.matches(preferences) {
        Matches::Found(found) => Some(found.iter().map(|own| own.path.as_str()).collect()),
        _ => None,
    }
}

fn online() -> Search {
    let mut search = Search::default();
    assert_eq!(search.tell_link(Link::Online), None);
    search
}

#[test]
fn earlier_matches_stay_until_there_are_others() {
    let mut search = online();
    assert_eq!(search.set_text(" re "), Some(true));
    assert_eq!(search.set_text("re"), None);
    assert_eq!(search.ask().as_deref(), Some("re"));
    assert_eq!(search.matches(Preferences::default()), Matches::Loading);
    search.tell("re", Ok(found(&["a/re.md", ".b/re.md"])));
    assert_eq!(paths(&search, true), Some(vec!["a/re.md", ".b/re.md"]));
    assert_eq!(paths(&search, false), Some(vec!["a/re.md"]));

    assert_eq!(search.set_text("rep"), Some(false));
    search.tell("re", Ok(found(&["re.md"])));
    assert_eq!(paths(&search, true), Some(vec!["re.md"]));
    assert_eq!(search.ask().as_deref(), Some("rep"));
    search.tell("re", Ok(vec![]));
    assert_eq!(paths(&search, true), Some(vec!["re.md"]));
    search.tell("rep", Ok(vec![]));
    assert_eq!(search.matches(Preferences::default()), Matches::Empty);
    // Nothing was found for the last text, which says nothing about this one.
    search.set_text("repo");
    assert_eq!(search.matches(Preferences::default()), Matches::Loading);
    search.set_text("");
    assert!(!search.is_on());
    assert_eq!(search.set_text("rep"), Some(true));
    assert_eq!(search.matches(Preferences::default()), Matches::Loading);
}

#[test]
fn a_problem_counts_more_than_earlier_matches() {
    let mut search = online();
    search.set_text("a");
    search.ask();
    search.tell("a", Ok(found(&["a"])));
    assert_eq!(search.again().as_deref(), Some("a"));
    search.tell("a", Err("too slow".into()));
    let preferences = Preferences::default();
    assert_eq!(search.matches(preferences), Matches::Failed("too slow"));
    search.again();
    assert_eq!(paths(&search, true), Some(vec!["a"]));
    search.tell("a", Ok(found(&["a"])));
    search.tell_link(Link::Offline);
    let gone = Matches::Failed("Host disconnected");
    assert_eq!(search.matches(preferences), gone);
    assert_eq!(search.tell_link(Link::Online).as_deref(), Some("a"));
}

#[test]
fn a_match_says_where_it_is() {
    let all = found(&["a/b/c.rs", "d"]);
    let parts: Vec<_> = all.iter().map(|own| (own.name(), own.folder())).collect();
    assert_eq!(parts, [("c.rs", "a/b"), ("d", "")]);
}
