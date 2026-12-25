//! What there is to see of the commands and files, and what the keys do.

use paseo_completion::{
    Chosen, Commands, File, Files, Key, Menu, Missing, Own, Pick, Place, Provided, Sign, Slash,
    Status, Typed,
};

fn provided(name: &str) -> Provided {
    Provided {
        name: name.into(),
        ..Provided::default()
    }
}

fn labels(menu: &Menu) -> Vec<&str> {
    let entries = menu.entries().iter();
    entries.map(|entry| entry.label.as_str()).collect()
}

fn of_commands(commands: Commands, place: Place, query: &str) -> Option<Menu> {
    Menu::of_commands(commands, place, query, Some("Mock"))
}

#[test]
fn the_best_command_is_next_to_the_text() {
    let all = [provided("review"), provided("compact")];
    let menu = |query| of_commands(Commands::Ready(&all), Place::Start, query).unwrap();
    assert_eq!(
        labels(&menu("")),
        ["/clear", "/exit", "/compact", "/review"]
    );
    // After as many letters, the names decide.
    assert_eq!(labels(&menu("c")), ["/compact", "/clear"]);
    let found = menu("com");
    let compact = &found.entries()[0];
    assert_eq!(compact.marks, vec![1..4]);
    assert_eq!(compact.pick, Pick::Command("compact".into()));
    let found = menu("quit");
    let exit = &found.entries()[0];
    assert_eq!(
        (&exit.pick, exit.sign),
        (&Pick::Own(Own::Exit), Sign::Archive)
    );
    assert_eq!(exit.tag, Some("Paseo"));
}

#[test]
fn lightning_is_left_out() {
    let command = Provided {
        name: "\u{26a1}fast".into(),
        description: "\u{26a1}\u{fe0f} Quick".into(),
        hint: "[what]".into(),
        is_skill: true,
    };
    let menu = of_commands(Commands::Ready(&[command]), Place::Inline, "fast").unwrap();
    let [entry] = menu.entries() else {
        panic!("one: {menu:?}")
    };
    assert_eq!((&*entry.label, &*entry.description), ("/fast", "Quick"));
    assert_eq!((entry.sign, entry.tag), (Sign::Skill, Some("Skill")));
    assert!(entry.marks.is_empty(), "they are of another text");
    assert_eq!(entry.pick, Pick::Command("\u{26a1}fast".into()));
}

#[test]
fn it_says_why_there_are_no_commands() {
    let status = |commands, place| match of_commands(commands, place, "") {
        Some(Menu::Status(status)) => Some(status),
        Some(Menu::Entries(entries)) => panic!("{entries:?}"),
        None => None,
    };
    let loading = |is_revealed| status(Commands::Loading { is_revealed }, Place::Start);
    assert_eq!(loading(false), None);
    assert_eq!(
        loading(true),
        Some(Status::Loading("Loading Mock commands...".into()))
    );
    let failed = Status::Failed {
        title: "Couldn't load Mock commands".into(),
        reason: "No".into(),
        can_retry: true,
    };
    assert_eq!(status(Commands::Failed("No"), Place::Start), Some(failed));
    let nothing = |commands, place, text| {
        assert_eq!(status(commands, place), Some(Status::Nothing(text)));
    };
    nothing(Commands::Ready(&[]), Place::Start, "No commands found");
    let draft = Place::StartOfDraft;
    let project = Commands::Missing(Missing::Project);
    nothing(project, draft, "Choose a project to see commands");
    let model = Commands::Missing(Missing::Model);
    nothing(model, draft, "Select a model to see commands");
}

#[test]
fn files_are_offered_with_their_paths() {
    let file = |path: &str, is_folder| File {
        path: path.into(),
        is_folder,
    };
    let menu = Menu::of_files(Files::Found(&[
        file("src/lib.rs", false),
        file("src", true),
    ]));
    assert_eq!(labels(&menu), ["src", "src/lib.rs"]);
    assert_eq!(menu.entries()[0].sign, Sign::Folder);
    assert_eq!(menu.entries()[1].pick, Pick::File("src/lib.rs".into()));

    let status = |files| match Menu::of_files(files) {
        Menu::Status(status) => status,
        Menu::Entries(entries) => panic!("{entries:?}"),
    };
    let nothing = Status::Nothing("No files or directories found");
    assert_eq!(status(Files::Found(&[])), nothing);
    let searching = Status::Loading("Searching workspace...".into());
    assert_eq!(status(Files::Searching), searching);
    assert!(matches!(
        status(Files::Failed("No")),
        Status::Failed {
            can_retry: false,
            ..
        }
    ));
}

#[test]
fn the_caret_goes_behind_what_was_chosen() {
    let typed = |text: &str, caret| match Typed::at(text, caret) {
        Some(Typed::Command(Slash { range, query })) => Slash { range, query },
        typed => panic!("{typed:?}"),
    };
    let completed = typed("/co", 3).complete("/co", "compact");
    assert_eq!(completed, ("/compact ".into(), 9));
    let text = "Use /re please";
    let completed = typed(text, 7).complete(text, "review");
    assert_eq!(completed, ("Use /review please".into(), 11));
}

#[test]
fn the_keys_go_around() {
    let mut chosen = Chosen::default();
    chosen.follow(Some("c"));
    assert_eq!((chosen.index(3), chosen.index(0)), (Some(2), None));
    chosen.go(Key::Down, 3);
    assert_eq!(chosen.index(3), Some(0));
    chosen.go(Key::Up, 3);
    chosen.go(Key::Up, 3);
    assert_eq!(chosen.index(3), Some(1));
    assert_eq!(chosen.index(1), Some(0), "there are fewer now");
    chosen.follow(Some("c"));
    assert_eq!(chosen.index(3), Some(1));
    chosen.follow(Some("co"));
    assert_eq!(chosen.index(3), Some(2));
    chosen.go(Key::Up, 0);
    assert_eq!(chosen.index(0), None);
}
