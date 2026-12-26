//! Types and pastes what `compare/record-hosts.mjs` did in the original's form for a direct
//! connection.

use paseo_hosts::{DirectConnection, Edit, Mode, Target};
use serde_json::{Value, json};

fn state(input: &DirectConnection) -> Value {
    match input {
        DirectConnection::Form(form) => json!({
            "mode": "form",
            "host": form.host,
            "port": form.port,
            "useTls": form.use_tls,
            "password": form.password,
        }),
        DirectConnection::Uri(uri) => json!({
            "mode": "uri",
            "uri": uri.uri,
            "prompt": uri.prompt.as_ref().map(|prompt| {
                json!({ "host": prompt.host, "password": prompt.password })
            }),
        }),
    }
}

fn target(input: &DirectConnection) -> Value {
    let (mut target, password) = match input.target() {
        Err(error) => return json!({ "error": error.to_string() }),
        Ok(Target::Direct {
            uri,
            endpoint,
            use_tls,
            password,
        }) => (
            json!({
                "kind": "direct",
                "uri": uri,
                "endpoint": endpoint.to_string(),
                "useTls": use_tls,
            }),
            password,
        ),
        Ok(Target::Relay { link, password }) => {
            (json!({ "kind": "relay", "link": link }), password)
        }
        Ok(Target::Ssh { .. }) => unreachable!("the form has none"),
    };
    if let Some(password) = password {
        target["password"] = password.reveal().into();
    }
    target
}

fn act(input: DirectConnection, step: &Value) -> DirectConnection {
    let text = || step["text"].as_str().unwrap().to_owned();
    let edit = || {
        if step["literal"] == true {
            return Edit::Literal;
        }
        let selection = &step["selection"];
        let place = |name: &str| selection[name].as_u64().map(|it| it as usize);
        Edit::From(
            place("start")
                .zip(place("end"))
                .map(|(start, end)| start..end),
        )
    };
    match step["act"].as_str().unwrap() {
        "host" => input.edit_host(text(), &edit()),
        "port" => input.edit_port(text(), &edit()),
        "password" => input.edit_password(text()),
        "tls" => input.set_tls(step["on"] == true),
        "commit" => input.commit_host(),
        "switch" if step["mode"] == "form" => input.switch(Mode::Form),
        "switch" => input.switch(Mode::Uri),
        "uri" => input.edit_uri(text()),
        "ask" => input.ask_for_password(),
        "answer" => input.answer_prompt(text()),
        other => panic!("{other}"),
    }
}

#[test]
fn it_reads_what_the_original_reads() {
    let mut wrong = 0;
    for story in include_str!("original-forms.jsonl").lines() {
        let steps: Vec<Value> = serde_json::from_str(story).unwrap();
        let mut input = DirectConnection::default();
        for step in &steps {
            let before = state(&input);
            input = act(input, step);
            let now = json!([state(&input), input.can_switch_to_form(), target(&input)]);
            let expected = json!([step["then"], step["form"], step["target"]]);
            if now != expected {
                wrong += 1;
                eprintln!("before {before}\nstep {step}\nnow {now}\n");
                break;
            }
        }
    }
    assert_eq!(wrong, 0, "stories differ");
}
