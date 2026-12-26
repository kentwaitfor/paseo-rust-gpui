//! Written after Paseo's tests of the same rules.

use jiff::Timestamp;
use paseo_content::changes::Kind;
use paseo_content::diff::{Body, Change, File, Hunk, Line, Side, Span, Spot};
use paseo_protocol::ReviewAttachmentMode;
use paseo_review::{
    About, Circumstances, Drafts, Editor, Hindrance, Key, Phase, Sending, attachment, sent_of,
};
use serde_json::{Value, json};

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_776_729_600 + second).unwrap()
}

fn key(workspace: &str) -> Key {
    let mode = ReviewAttachmentMode::Base;
    Key::new("local", Some(workspace), "/repo", mode, Some("main"), false)
}

fn spot(path: &str, side: Side, number: u64) -> Spot {
    Spot {
        path: path.into(),
        side,
        number,
    }
}

fn line(kind: Kind, text: &str) -> Line {
    Line {
        kind,
        text: text.into(),
        pieces: vec![],
    }
}

fn file() -> File {
    let span = Span {
        start: 40,
        count: 4,
    };
    File {
        path: "src/example.ts".into(),
        old_path: None,
        change: Change::Modified,
        additions: 1,
        deletions: 1,
        body: Body::Hunks(vec![Hunk {
            old: span,
            new: span,
            lines: vec![
                line(Kind::Header, "@@ -40,4 +40,4 @@"),
                line(Kind::Context, "const before = true;"),
                line(Kind::Removed, "const value = oldValue;"),
                line(Kind::Added, "const value = newValue;"),
                line(Kind::Context, "return value;"),
            ],
        }]),
    }
}

fn about() -> About {
    About {
        folder: "/repo".into(),
        mode: ReviewAttachmentMode::Base,
        base: Some("main".into()),
    }
}

#[test]
fn an_agent_gets_the_lines_around_a_comment() {
    let mut drafts = Drafts::default();
    let one = key("one");
    let there = spot("src/example.ts", Side::New, 41);
    drafts.add(&one, there, "Please simplify this.", at(0));
    drafts.add(&one, spot("src/gone.ts", Side::New, 99), "Stale.", at(0));
    let files = [file()];
    let made = attachment(&about(), drafts.comments(&one), files.iter()).expect("a line is there");
    assert_eq!(
        serde_json::to_value(&made).unwrap(),
        json!({
            "type": "review",
            "mimeType": "application/paseo-review",
            "cwd": "/repo",
            "mode": "base",
            "baseRef": "main",
            "comments": [{
                "filePath": "src/example.ts",
                "side": "new",
                "lineNumber": 41,
                "body": "Please simplify this.",
                "context": {
                    "hunkHeader": "@@ -40,4 +40,4 @@",
                    "targetLine": {
                        "oldLineNumber": null, "newLineNumber": 41,
                        "type": "add", "content": "const value = newValue;",
                    },
                    "lines": [
                        {
                            "oldLineNumber": 40, "newLineNumber": 40,
                            "type": "context", "content": "const before = true;",
                        },
                        {
                            "oldLineNumber": 41, "newLineNumber": null,
                            "type": "remove", "content": "const value = oldValue;",
                        },
                        {
                            "oldLineNumber": null, "newLineNumber": 41,
                            "type": "add", "content": "const value = newValue;",
                        },
                        {
                            "oldLineNumber": 42, "newLineNumber": 42,
                            "type": "context", "content": "return value;",
                        },
                    ],
                },
            }],
        })
    );
    // Only the first of the two went with it.
    let sent = sent_of(drafts.comments(&one), &made);
    assert_eq!(sent, drafts.comments(&one)[..1]);

    let nothing = attachment(&about(), &drafts.comments(&one)[1..], files.iter());
    assert_eq!(nothing, None);
}

#[test]
fn what_was_sent_goes_away_and_what_changed_since_stays() {
    let mut drafts = Drafts::default();
    let (one, other) = (key("one"), key("other"));
    let there = || spot("src/example.ts", Side::New, 41);
    drafts.add(&one, there(), "First", at(0));
    drafts.add(&one, there(), "Before", at(0));
    drafts.add(&other, there(), "Other", at(0));
    let sent = drafts.comments(&one).to_vec();
    assert_ne!(sent[0].id, sent[1].id);
    drafts.save(&one, Some(&sent[1].id), there(), "After", at(0));
    drafts.add(&one, there(), "Added", at(1));

    assert!(drafts.clear_sent(&one, &sent));
    let texts: Vec<_> = drafts.comments(&one).iter().map(|one| &*one.text).collect();
    assert_eq!(texts, ["After", "Added"]);
    assert_eq!(drafts.comments(&other).len(), 1);
    assert!(!drafts.clear_sent(&one, &sent));
}

#[test]
fn a_comment_that_was_sent_while_it_was_changed_becomes_a_new_one() {
    let mut drafts = Drafts::default();
    let one = key("one");
    let there = spot("src/example.ts", Side::New, 41);
    let sent = drafts.add(&one, there, "First", at(0)).clone();
    let mut editor = Editor::of(&sent);
    drafts.clear_sent(&one, std::slice::from_ref(&sent));

    editor.text = " \n".into();
    assert!(!editor.save(&mut drafts, &one, at(1)));
    editor.text = " Changed \n".into();
    assert!(editor.save(&mut drafts, &one, at(1)));
    let made = drafts.comments(&one)[0].clone();
    assert_eq!(made.text, "Changed");
    assert_ne!(made.id, sent.id);

    let mut editor = Editor::of(&made);
    editor.text = "Again".into();
    editor.save(&mut drafts, &one, at(2));
    let [now] = drafts.comments(&one) else {
        panic!("there is one");
    };
    assert_eq!(
        (&*now.text, now.created, now.updated),
        ("Again", at(1), at(2))
    );
    assert!(drafts.delete(&one, &made.id));
    assert!(!drafts.delete(&one, &made.id));
}

fn kept() -> Value {
    json!({
        "state": { "drafts": { "review:key": [{
            "id": "comment-1",
            "filePath": "src/example.ts",
            "side": "new",
            "lineNumber": 41,
            "body": "Keep me.",
            "createdAt": "2026-04-21T00:00:00.000Z",
            "updatedAt": "2026-04-21T00:00:01.500Z",
        }] } },
        "version": 2,
    })
}

#[test]
fn comments_are_kept_as_paseo_keeps_them() {
    let drafts = Drafts::read(&kept().to_string());
    let written: Value = serde_json::from_str(&drafts.write()).unwrap();
    assert_eq!(written, kept());

    let mut old = kept();
    old["version"] = 1.into();
    old["state"]["activeModesByScope"] = json!({ "review:scope": "base" });
    assert_eq!(Drafts::read(&old.to_string()), drafts);
}

#[test]
fn one_part_that_is_wrong_makes_all_of_it_wrong() {
    let spoil = |change: &dyn Fn(&mut Value)| {
        let mut kept = kept();
        change(&mut kept["state"]["drafts"]["review:key"][0]);
        Drafts::read(&kept.to_string())
    };
    assert_ne!(spoil(&|_| ()), Drafts::default());
    let changes: [&dyn Fn(&mut Value); 5] = [
        &|one| one["lineNumber"] = 0.into(),
        &|one| one["side"] = "left".into(),
        &|one| one["more"] = true.into(),
        &|one| one["createdAt"] = "yesterday".into(),
        &|one| *one = json!({ "id": "bad", "filePath": "src/example.ts" }),
    ];
    for change in changes {
        assert_eq!(spoil(change), Drafts::default());
    }
    for text in ["", "null", "[]", r#"{"state":{"drafts":[]}}"#] {
        assert_eq!(Drafts::read(text), Drafts::default());
    }
}

#[test]
fn the_button_tells_why_nothing_can_be_sent() {
    let fine = Circumstances {
        comments: 2,
        sendable: 1,
        agents: 1,
        is_offline: false,
    };
    let sending = Sending::new(&Phase::Idle, fine).unwrap();
    assert_eq!(sending.label, "Send feedback (1)");
    assert!(sending.can_send && sending.notice.is_none());

    let cases = [
        (
            Circumstances {
                agents: 0,
                is_offline: true,
                ..fine
            },
            Hindrance::NoAgent,
        ),
        (
            Circumstances {
                sendable: 0,
                is_offline: true,
                ..fine
            },
            Hindrance::Offline,
        ),
        (
            Circumstances {
                sendable: 0,
                ..fine
            },
            Hindrance::NoLine,
        ),
    ];
    for (now, why) in cases {
        let sending = Sending::new(&Phase::Idle, now).unwrap();
        assert!(!sending.can_send);
        assert_eq!(sending.notice.as_deref(), Some(why.message()));
    }

    let sending = Sending::new(&Phase::Sending(1), fine).unwrap();
    assert_eq!(sending.label, "Sending feedback (1)");
    assert!(!sending.can_send);

    let none = Circumstances {
        comments: 0,
        sendable: 0,
        ..fine
    };
    assert_eq!(Sending::new(&Phase::Idle, none), None);
    let failed = Phase::failed(None);
    let sending = Sending::new(&failed, none).unwrap();
    assert!(!sending.has_button && sending.has_failed);
    // It can be tried again.
    assert!(Sending::new(&failed, fine).unwrap().can_send);
}
