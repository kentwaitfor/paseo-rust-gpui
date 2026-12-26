//! Chooses the daemons whose workspaces are in the list. What is left then is in `listed.rs`.

use paseo_workspaces::{Arrange, Arrangement, Filter, HostId, Labelled, ProjectKey};

fn host(id: &str) -> HostId {
    HostId(id.into())
}

fn choose(own: &mut Arrangement, choices: &[Arrange]) {
    for choice in choices {
        own.apply(choice);
    }
}

#[test]
fn several_daemons_can_be_chosen() {
    let mut own = Arrangement::default();
    let [one, two] = ["one", "two"].map(host);
    choose(
        &mut own,
        &[Arrange::Host(one.clone()), Arrange::Host(two.clone())],
    );
    assert_eq!(own.filter.hosts, [one.clone(), two.clone()]);
    choose(&mut own, &[Arrange::Host(one)]);
    assert_eq!(own.filter.hosts, [two]);
    choose(&mut own, &[Arrange::AllHosts]);
    assert_eq!(own.filter, Filter::default());
}

#[test]
fn clearing_the_filters_keeps_the_daemons() {
    let mut own = Arrangement::default();
    let one = host("one");
    let narrow = [
        Arrange::Host(one.clone()),
        Arrange::Project(ProjectKey("project".into())),
        Arrange::Label(Labelled::Not),
    ];
    choose(&mut own, &narrow);
    choose(&mut own, &[Arrange::Unfiltered]);
    assert_eq!(own.filter, Filter::focus(one));
}

#[test]
fn removed_daemons_are_forgotten() {
    let mut filter = Filter::focus(host("one"));
    filter.toggle_host(&host("two"));
    filter.retain_hosts(&["two", "three"].map(host));
    assert_eq!(filter, Filter::focus(host("two")));
}
