//! Fills in the forms that `compare/record-project-config.mjs` gave to the original.

use paseo_settings::project::{Draft, Prompt, Script};
use serde_json::{Value, json};

fn shown(draft: &Draft) -> Value {
    let scripts = draft.scripts().iter().map(|script| {
        let [kind, port] = [script.kind(), script.port()];
        json!([script.name, script.command.text, kind, port])
    });
    json!({
        "setup": draft.setup.text,
        "teardown": draft.teardown.text,
        "scripts": scripts.collect::<Vec<_>>(),
        "prompts": Prompt::ALL.map(|prompt| draft.prompt(prompt)),
    })
}

fn change(draft: &mut Draft, change: &Value) {
    let text = |at: usize| change[at].as_str().unwrap().to_owned();
    let script = change[1].as_u64().map(|at| draft.scripts()[at as usize].id);
    let mut edit = |edit: &dyn Fn(&mut Script)| edit(draft.script_mut(script.unwrap()).unwrap());
    match change[0].as_str().unwrap() {
        "setup" => draft.setup.text = text(1),
        "teardown" => draft.teardown.text = text(1),
        "prompt" => {
            let all = Prompt::ALL.into_iter();
            let prompt = all.into_iter().find(|one| change[1] == one.as_str());
            draft.set_prompt(prompt.unwrap(), text(2));
        }
        "add" => _ = draft.add_script(),
        "remove" => draft.remove_script(script.unwrap()),
        "name" => edit(&|script| script.name = text(2)),
        "command" => edit(&|script| script.command.text = text(2)),
        "service" => edit(&|script| script.set_service(change[2] == true)),
        other => panic!("{other} has no case"),
    }
}

#[test]
fn the_form_reads_and_writes_files_as_the_original_does() {
    let stories = include_str!("original-project-config.jsonl").lines();
    for (at, story) in stories.enumerate() {
        let story: Value = serde_json::from_str(story).unwrap();
        let base: Value = serde_json::from_str(story["base"].as_str().unwrap()).unwrap();
        let mut draft = Draft::of(&base);
        assert_eq!(shown(&draft), story["read"], "story {at}: {base}");
        for one in story["changes"].as_array().unwrap() {
            change(&mut draft, one);
        }
        assert_eq!(shown(&draft), story["shown"], "story {at}: {base}");
        // As texts, because the order of the keys counts.
        assert_eq!(
            draft.apply().to_string(),
            story["written"].as_str().unwrap(),
            "story {at}: {base} and {}",
            story["changes"]
        );
    }
}

#[test]
fn a_script_that_was_left_blank_goes() {
    let mut draft = Draft::of(&json!({ "scripts": { "dev": { "command": "npm run dev" } } }));
    let blank = draft.add_script();
    assert!(!draft.can_save());
    draft.leave_script(blank);
    assert!(draft.can_save());
    assert_eq!(draft.scripts().len(), 1);

    let named = draft.add_script();
    assert_ne!(named, blank);
    draft.script_mut(named).unwrap().name = "test".into();
    draft.leave_script(named);
    assert!(draft.script(named).is_some());
    assert!(!draft.can_save(), "it has no command");
}

#[test]
fn a_script_is_told_in_one_line() {
    let draft = Draft::of(&json!({ "scripts": {
        "dev": { "command": ["npm ci", "npm run dev"], "type": "service", "port": 3000 },
        "nothing": {},
    } }));
    let hints: Vec<_> = draft.scripts().iter().map(Script::hint).collect();
    assert_eq!(hints, ["service · port 3000 · npm ci", ""]);
}
