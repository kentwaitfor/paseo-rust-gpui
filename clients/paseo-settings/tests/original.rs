//! Reads and changes the choices that `compare/record-settings.mjs` gave to the original.

use std::collections::BTreeMap;

use paseo_settings::{
    ChatDisplay, Device, MIGRATIONS, PullRequestPlace, SETTINGS, SendBehavior, SendShortcut,
    ServiceUrls, Settings, SyntaxTheme, ThemeChoice, TitleSource, Trailing, Write, load,
};
use serde_json::{Map, Value, json};

type Texts = BTreeMap<String, String>;

fn keep(texts: &mut Texts, write: Write) {
    texts.insert(write.name.into(), write.text);
}

fn value(texts: &Texts, name: &str) -> Value {
    serde_json::from_str(&texts[name]).unwrap()
}

/// Only what the port knows, because the original also fills in the rest.
fn known(texts: &Texts, wanted: &Value) -> Value {
    let kept = value(texts, SETTINGS);
    let names = wanted.as_object().unwrap().keys();
    let known: Map<_, _> = names
        .map(|name| (name.clone(), kept[name].clone()))
        .collect();
    known.into()
}

fn choose(settings: &mut Settings, name: &str, value: &Value) {
    macro_rules! named {
        ($name:ident) => {
            *$name::ALL.iter().find(|one| value == one.as_str()).unwrap()
        };
    }
    match name {
        "theme" => settings.theme = named!(ThemeChoice),
        "syntaxTheme" => settings.syntax_theme = named!(SyntaxTheme),
        "sendBehavior" => settings.send_behavior = named!(SendBehavior),
        "sendShortcut" => settings.send_shortcut = named!(SendShortcut),
        "serviceUrlBehavior" => settings.service_urls = named!(ServiceUrls),
        "workspaceTitleSource" => settings.title_source = named!(TitleSource),
        "sidebarWorkspaceTrailing" => settings.trailing = named!(Trailing),
        "chatDisplay" => settings.chat_display = named!(ChatDisplay),
        "pullRequestOpenLocation" => settings.pull_request_place = named!(PullRequestPlace),
        "autoExpandReasoning" => settings.expands_thoughts = value == true,
        "chatOutlineEnabled" => settings.has_outline = value == true,
        "vimKeybindings" => settings.has_vim_keys = value == true,
        _ => panic!("{name} has no case"),
    }
}

fn compare(stories: &str, device: Device) {
    for (number, story) in stories.lines().enumerate() {
        let story: Value = serde_json::from_str(story).unwrap();
        let mut texts: Texts = serde_json::from_value(story["kept"].clone()).unwrap();
        let loaded = load(device, |name| texts.get(name).cloned());
        let names: Vec<_> = loaded.writes.iter().map(|write| write.name).collect();
        assert_eq!(
            Value::from(names),
            story["writes"],
            "story {number}: {story}"
        );
        for write in loaded.writes {
            keep(&mut texts, write);
        }
        let mut kept = loaded.kept;
        assert_eq!(
            value(&texts, MIGRATIONS),
            story["migrations"],
            "story {number}"
        );

        // Writing it once more shows how it was read, also where nothing had to be written.
        let mut again = Texts::new();
        keep(&mut again, kept.clone().change(|_| ()));
        assert_eq!(
            known(&again, &story["read"]),
            story["read"],
            "story {number}: {story}"
        );

        let (name, chosen) = story["change"].as_object().unwrap().iter().next().unwrap();
        keep(
            &mut texts,
            kept.change(|settings| choose(settings, name, chosen)),
        );
        let then = &story["then"];
        assert_eq!(
            known(&texts, &then["settings"]),
            then["settings"],
            "story {number}"
        );
        assert_eq!(
            value(&texts, SETTINGS)["newer"],
            then["newer"],
            "story {number}"
        );
    }
}

#[test]
fn a_desk_keeps_choices_as_the_original_does() {
    let stories = include_str!("original-settings.jsonl");
    assert!(stories.lines().count() >= 200);
    compare(stories, Device::Desk);
}

#[test]
fn a_phone_keeps_choices_as_the_original_does() {
    let stories = include_str!("original-settings-phone.jsonl");
    assert!(stories.lines().count() >= 100);
    compare(stories, Device::Phone);
}

#[test]
fn what_is_chosen_for_the_usage_is_kept_as_it_is() {
    let chosen = json!({"mode": "remaining", "later": [1]});
    let mut kept = load(Device::Desk, |_| None).kept;
    let before: Value = serde_json::from_str(&kept.change(|_| ()).text).unwrap();
    assert_eq!(before.get("usage"), None);

    let write = kept.change(|settings| settings.usage = chosen.clone());
    let again = load(Device::Desk, |name| {
        (name == write.name).then(|| write.text.clone())
    });
    assert_eq!(again.kept.settings().usage, chosen);
}
