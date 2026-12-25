//! What the finder asks the hosts, and what it makes of their answers.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use paseo_archive::Place;
use paseo_client::Failure;
use paseo_client::directory::{Progress, Shown, Workspaces};
use paseo_client::synced::{AgentArchive, Collection, Numbered, Snapshot, WorkspaceArchive};
use paseo_command_center::{Archived, Tab};
use paseo_command_center_contents::{
    Answer, Around, Ask, Can, Finder, Host, Hosts, Link, Look, latest_agents, latest_workspaces,
};
use paseo_protocol::{ArchiveHeadMeta, CreationSnapshotWorkspace};
use paseo_workspaces::{Activities, HostId, WorkspaceKey};
use serde_json::{Value, json};

const EVERYTHING: [&str; 3] = [
    "workspaceArchiveList",
    "archivedAgentsFilter",
    "archiveHeads",
];
const TIME: &str = "2026-01-01T00:00:00.000Z";

fn home() -> HostId {
    HostId("home".into())
}

fn open() -> WorkspaceKey {
    WorkspaceKey {
        host: home(),
        id: "w1".into(),
    }
}

fn workspace(folder: &str) -> CreationSnapshotWorkspace {
    let said = json!({
        "id": "w1", "projectId": null, "projectDisplayName": null, "projectRootPath": null, "projectKind": null,
        "workspaceDirectory": folder, "workspaceKind": "worktree", "name": "One", "status": "done", "activityAt": null,
        "scripts": [], "archivingAt": null,
    });
    serde_json::from_value(said).expect("a workspace")
}

fn host(can: &[&str], workspaces: &[CreationSnapshotWorkspace]) -> Host {
    Host {
        id: home(),
        name: "Home".into(),
        link: Link::Connected,
        can: Can::of(|feature| can.contains(&feature)),
        directory: Shown {
            workspaces: Workspaces::new([], workspaces.to_vec()),
            agents_progress: Progress::Ready,
            workspaces_progress: Progress::Ready,
            ..Shown::default()
        },
        activities: Rc::new(Activities::default()),
        latest_workspaces: None,
        latest_agents: BTreeMap::new(),
    }
}

fn head<R: paseo_client::synced::Resource<About = ArchiveHeadMeta>>(
    items: impl IntoIterator<Item = Value>,
    complete: bool,
) -> Collection<R>
where
    R::Item: serde::de::DeserializeOwned,
{
    let items = items.into_iter().map(|item| Numbered {
        seq: 1,
        value: serde_json::from_value(item).expect("an item"),
    });
    Collection::new(Snapshot {
        items: items.collect(),
        about: ArchiveHeadMeta {
            has_older: !complete,
            complete,
        },
    })
}

fn put(id: &str, background: bool) -> Value {
    json!({
        "workspaceId": id, "projectId": null, "projectName": null, "name": id, "branch": null, "archivedAt": TIME,
        "agents": [], "background": background,
    })
}

/// With an archive that it has told as a whole.
fn with_archive(mut host: Host) -> Host {
    let workspaces = [put("old", false), put("robot", true)];
    let told = head::<WorkspaceArchive>(workspaces, true);
    host.latest_workspaces = Some(latest_workspaces(&host.id, &told));
    let agent = json!({ "id": "a1", "title": null, "provider": "claude", "archivedAt": TIME });
    let place = Place {
        host: home(),
        workspace: "w1".into(),
    };
    let told = head::<AgentArchive>([agent], true);
    host.latest_agents = [("w1".into(), latest_agents(&place, &told))].into();
    host
}

fn finder(host: Host, shows_background: bool) -> Finder {
    let mut finder = Finder::default();
    finder.set_hosts(Hosts(vec![host]));
    finder.set_around(Around {
        open: Some(open()),
        shows_background,
    });
    finder
}

fn tab(tab: Tab, typed: &str) -> Option<Look> {
    Some(Look {
        typed: typed.into(),
        tab: Some(tab),
        is_for_files: false,
    })
}

fn files(typed: &str) -> Option<Look> {
    Some(Look {
        typed: typed.into(),
        tab: None,
        is_for_files: true,
    })
}

fn archived(finder: &Finder) -> Vec<String> {
    let rows = finder.contents().archived.into_iter();
    let name = |row| match row {
        Archived::Agent(agent) => agent.title.clone(),
        Archived::Workspace(hit) => hit.workspace.title.clone(),
    };
    rows.map(name).collect()
}

fn latest(finder: &Finder) -> Vec<String> {
    let rows = finder.contents().latest_archived;
    rows.iter().map(|row| row.title.clone()).collect()
}

fn refused() -> Failure {
    Failure::Refused {
        error: "No such folder".into(),
        code: Some("gone".into()),
        request: Some("some_request".into()),
        in_answer: false,
    }
}

#[test]
fn all_and_workspaces_end_with_the_latest_and_search_once_something_is_typed() {
    let mut finder = finder(with_archive(host(&EVERYTHING, &[workspace("/one")])), false);
    for which in [Tab::All, Tab::Workspaces] {
        finder.look(tab(which, " "));
        assert_eq!(latest(&finder), ["old"]);
        assert!(archived(&finder).is_empty());
        finder.look(tab(which, "robot"));
        assert!(latest(&finder).is_empty());
        assert_eq!(archived(&finder), ["robot"], "in the background, too");
    }
    finder.look(tab(Tab::Actions, "robot"));
    assert!(archived(&finder).is_empty() && latest(&finder).is_empty());
    assert!(finder.take_asks().is_empty(), "the host told everything");
}

#[test]
fn the_archive_lists_the_agents_of_the_open_workspace_first() {
    let host = with_archive(host(&EVERYTHING, &[workspace("/one")]));
    let mut finder = finder(host.clone(), false);
    finder.look(tab(Tab::Archived, ""));
    assert_eq!(archived(&finder), ["New session", "old"]);

    // What the sidebar shows counts from when the command center opens.
    finder.set_around(Around {
        open: Some(open()),
        shows_background: true,
    });
    finder.look(tab(Tab::All, ""));
    finder.look(tab(Tab::Archived, ""));
    assert_eq!(archived(&finder), ["New session", "old"]);
    finder.look(None);
    finder.look(tab(Tab::Archived, ""));
    assert_eq!(archived(&finder), ["New session", "old", "robot"]);
}

#[test]
fn the_latest_ones_do_not_grow_while_they_are_shown() {
    let mut own = host(&EVERYTHING, &[]);
    let mut finder = finder(own.clone(), false);
    finder.look(tab(Tab::All, ""));
    own = with_archive(own);
    finder.set_hosts(Hosts(vec![own]));
    assert!(latest(&finder).is_empty());
    finder.look(tab(Tab::Workspaces, ""));
    assert_eq!(latest(&finder), ["old"]);
}

#[test]
fn a_host_without_latest_ones_is_asked_and_the_archive_comes_at_once() {
    let own = host(&EVERYTHING[..2], &[workspace("/one")]);
    let mut finder = finder(own, false);
    finder.look(tab(Tab::Archived, ""));
    let mut asks = finder.take_asks();
    let Some(Ask::Workspaces(host, request, workspaces)) = asks.pop() else {
        panic!("{asks:?}")
    };
    let Some(Ask::Agents(place, agents_request, agents)) = asks.pop() else {
        panic!("{asks:?}")
    };
    assert_eq!(
        (request.limit, request.include_background),
        (200, Some(false))
    );
    assert_eq!((request.query, request.before), (None, None));
    let filter = agents_request.filter.expect("a filter");
    assert_eq!(filter.workspace_id.as_deref(), Some("w1"));
    assert_eq!(
        (filter.archived_only, filter.exclude_subagents),
        (Some(true), Some(true))
    );
    assert_eq!(filter.include_background, None);

    let answer = json!({
        "type": "workspace.archive.list.response",
        "payload": { "requestId": "1", "workspaces": [put("old", false)], "hasMore": false },
    });
    let answer = serde_json::from_value(answer).expect("an answer");
    finder.answer(Answer::Workspaces(host, workspaces, Ok(answer)));
    let waits = finder.contents().waits;
    assert!(waits.archive && waits.archive_is_new);
    assert!(archived(&finder).is_empty());
    finder.answer(Answer::Agents(place, agents, Err(refused())));
    let contents = finder.contents();
    assert_eq!(archived(&finder), ["old"]);
    assert!(!contents.waits.archive && !contents.waits.archive_is_new);
    let error = contents.error.expect("a reason");
    assert_eq!(error, "No such folder requestType=some_request code=gone");
}

#[test]
fn whoever_types_is_not_asked_at_each_letter() {
    let mut finder = finder(host(&EVERYTHING[..1], &[]), false);
    finder.look(tab(Tab::All, "o"));
    assert_eq!(finder.take_asks().len(), 1);
    finder.look(tab(Tab::All, "ol"));
    assert!(finder.take_asks().is_empty());
    let mut waits = finder.take_waits();
    let (pause, wait) = waits.pop().expect("a pause");
    assert_eq!((pause, waits.len()), (Duration::from_millis(200), 0));
    finder.go_on(wait);
    assert_eq!(finder.take_asks().len(), 1);
}

fn found(paths: &[&str], error: Option<&str>) -> Value {
    let entries = paths
        .iter()
        .map(|path| json!({ "path": path, "kind": "file" }));
    json!({
        "type": "directory_suggestions_response",
        "payload": { "directories": [], "entries": entries.collect::<Vec<_>>(), "error": error, "requestId": "1" },
    })
}

/// Waits as long as it has to, and answers.
fn answer_files(finder: &mut Finder, pause: u64, typed: &str, answer: Result<Value, Failure>) {
    for (wait, what) in finder.take_waits() {
        assert_eq!(wait, Duration::from_millis(pause));
        finder.go_on(what);
    }
    let mut asks = finder.take_asks();
    let Some(Ask::Files(_, request, ticket)) = asks.pop() else {
        panic!("{asks:?}")
    };
    assert!(asks.is_empty());
    assert_eq!(
        (request.cwd.as_deref(), &*request.query),
        (Some("/one"), typed)
    );
    assert_eq!(
        (request.include_files, request.include_directories),
        (Some(true), Some(false))
    );
    assert_eq!(request.limit, Some(100));
    let answer = answer.map(|answer| serde_json::from_value(answer).expect("an answer"));
    finder.answer(Answer::Files(ticket, answer));
}

fn paths(finder: &Finder) -> Vec<String> {
    let files = finder.contents().files;
    files.iter().map(ToString::to_string).collect()
}

#[test]
fn files_stay_until_the_next_ones_are_found() {
    let mut finder = finder(host(&[], &[workspace("/one")]), false);
    finder.look(files(""));
    assert!(finder.contents().waits.files);
    answer_files(&mut finder, 0, "", Ok(found(&["src\\main.rs"], None)));
    assert_eq!(paths(&finder), ["src/main.rs"]);
    assert!(!finder.contents().waits.files);

    finder.look(files("lib "));
    assert_eq!(paths(&finder), ["src/main.rs"]);
    assert!(finder.contents().waits.files);
    answer_files(&mut finder, 100, "lib ", Ok(found(&["lib.rs"], None)));
    assert_eq!(paths(&finder), ["lib.rs"]);

    finder.look(files("x"));
    answer_files(&mut finder, 100, "x", Err(refused()));
    assert!(paths(&finder).is_empty());
    assert_eq!(finder.contents().error.as_deref(), Some("No such folder"));
    finder.look(files("y"));
    assert_eq!(finder.contents().error, None);
    answer_files(&mut finder, 100, "y", Ok(found(&["y"], Some("Too many"))));
    assert_eq!(finder.contents().error.as_deref(), Some("Too many"));

    finder.look(tab(Tab::All, ""));
    assert_eq!(finder.contents().error, None);
}

#[test]
fn an_answer_that_comes_too_late_says_nothing() {
    let mut finder = finder(host(&[], &[workspace("/one")]), false);
    finder.look(files(""));
    let (_, wait) = finder.take_waits().pop().expect("a question");
    finder.go_on(wait);
    let Some(Ask::Files(_, _, ticket)) = finder.take_asks().pop() else {
        panic!("a question")
    };
    finder.look(files("new"));
    let late = serde_json::from_value(found(&["late"], None)).expect("an answer");
    finder.answer(Answer::Files(ticket, Ok(late)));
    assert!(paths(&finder).is_empty() && finder.contents().waits.files);
    // Neither does a pause that is over too late.
    finder.go_on(wait);
    assert!(finder.take_asks().is_empty());
}

#[test]
fn files_wait_for_the_folder_and_are_asked_for_again_after_a_new_connection() {
    let mut own = host(&[], &[]);
    own.directory.workspaces_progress = Progress::Loading;
    own.link = Link::Connecting;
    let mut finder = finder(own.clone(), false);
    finder.look(files(""));
    assert!(finder.contents().waits.files && finder.take_waits().is_empty());
    own.link = Link::Away;
    finder.set_hosts(Hosts(vec![own]));
    assert!(!finder.contents().waits.files);

    let mut own = host(&[], &[workspace("/one")]);
    finder.set_hosts(Hosts(vec![own.clone()]));
    // It came with the connection, so it is asked for once.
    answer_files(&mut finder, 0, "", Ok(found(&["a"], None)));
    own.link = Link::Away;
    finder.set_hosts(Hosts(vec![own.clone()]));
    assert!(finder.take_waits().is_empty() && !finder.contents().waits.files);
    own.link = Link::Connected;
    finder.set_hosts(Hosts(vec![own]));
    assert_eq!(paths(&finder), ["a"]);
    answer_files(&mut finder, 0, "", Ok(found(&["b"], None)));
    assert_eq!(paths(&finder), ["b"]);
}

#[test]
fn workspaces_are_on_their_way_until_each_connected_host_has_told_them() {
    let waits = |own: &Host| {
        let mut finder = finder(own.clone(), false);
        finder.look(tab(Tab::All, ""));
        finder.contents().waits.workspaces
    };
    let mut own = host(&[], &[]);
    assert!(!waits(&own));
    own.directory.workspaces_progress = Progress::Loading;
    assert!(waits(&own));
    own.link = Link::Away;
    assert!(!waits(&own));
    own.directory.agents_progress = Progress::Loading;
    assert!(waits(&own));
}
