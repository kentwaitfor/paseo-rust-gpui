//! Plays the stories that `compare/record-new-agents.mjs` played with the original's form for a new
//! agent.

use paseo_client::directory::Choice;
use paseo_client::prompts::Draft;
use paseo_composer::{Available, Form, Known, LastUsed, Setup, Start};
use paseo_protocol::ProviderSnapshotEntry;
use serde_json::{Value, json};

struct Story {
    form: Form,
    last: LastUsed,
    is_connected: bool,
    providers: Option<Vec<ProviderSnapshotEntry>>,
    asked: Option<Setup>,
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(Into::into)
}

impl Story {
    fn new(told: &Value) -> Self {
        let start = &told["start"];
        let start = Start {
            provider: text(&start["provider"]),
            model: text(&start["model"]),
            mode: text(&start["modeId"]),
            thinking: text(&start["thinkingOptionId"]),
            options: serde_json::from_value(told["seed"].clone()).unwrap(),
            system_prompt: text(&start["systemPrompt"]),
        };
        let mut story = Self {
            form: Form::new(start),
            last: LastUsed::read(Some(&told["last"].to_string())),
            is_connected: true,
            providers: None,
            asked: None,
        };
        story.settle();
        story
    }

    fn settle(&mut self) {
        let known = Known {
            is_connected: self.is_connected,
            providers: self.providers.as_deref(),
        };
        self.form.follow(known, &self.last);
        if let Some(question) = self.form.question(known, "/repo") {
            self.asked = Some(question);
        }
    }

    fn act(&mut self, step: &Value) {
        if let Some(providers) = step.get("providers") {
            self.providers = Some(serde_json::from_value(providers.clone()).unwrap());
        }
        if let Some(connected) = step.get("connected") {
            self.is_connected = connected == true;
        }
        let known = Known {
            is_connected: self.is_connected,
            providers: self.providers.as_deref(),
        };
        if let Some(pick) = step.get("pick") {
            let [provider, model] = ["provider", "model"].map(|key| pick[key].as_str().unwrap());
            self.form.pick(known, &mut self.last, provider, model);
        }
        if let Some(profile) = step.get("profile") {
            let profile = serde_json::from_value(profile.clone()).unwrap();
            self.form.apply(known, &mut self.last, &profile);
        }
        let mode = text(&step["mode"]).map(Choice::Mode);
        let thinking = text(&step["thinking"]).map(Choice::Thinking);
        let option = step
            .get("option")
            .map(|option| Choice::Option(text(&option[0]).unwrap(), option[1].clone()));
        for choice in [mode, thinking, option].into_iter().flatten() {
            self.form.choose(known, &mut self.last, choice);
        }
        if let Some(answer) = step.get("answer") {
            let answer = Available {
                controls: serde_json::from_value(answer["controls"].clone()).unwrap(),
                options: serde_json::from_value(answer["options"].clone()).unwrap(),
            };
            self.form.told(self.asked.clone().unwrap(), answer);
        }
        if step["remember"] == true {
            self.form.remember(known, &mut self.last);
        }
        self.settle();
    }

    fn now(&self) -> Value {
        let known = Known {
            is_connected: self.is_connected,
            providers: self.providers.as_deref(),
        };
        let agent = self
            .form
            .agent(known, "draft", "w", "/repo", Draft::default());
        let last: Value = serde_json::from_str(&self.last.write()).unwrap();
        json!({
            "agent": {
                "provider": agent.provider,
                "model": agent.model.unwrap_or_default(),
                "mode": agent.mode.unwrap_or_default(),
                "thinking": agent.thinking.unwrap_or_default(),
                "systemPrompt": agent.system_prompt.unwrap_or_default(),
                "options": agent.options,
            },
            "commands": self.form.commanded(known, "/repo"),
            "shown": self.form.options().options,
            "problem": self.form.problem(known, "go", false, Some("/repo")),
            "last": last,
        })
    }
}

#[test]
fn new_agents_get_what_the_original_gives_them() {
    let stories = include_str!("original-new-agents.jsonl").lines();
    for (number, story) in stories.enumerate() {
        let told: Value = serde_json::from_str(story).unwrap();
        let mut story = Story::new(&told);
        for (at, step) in told["steps"].as_array().unwrap().iter().enumerate() {
            story.act(step);
            let now = story.now();
            assert_eq!(now, step["now"], "story {number}, step {at}: {step}");
        }
    }
}
