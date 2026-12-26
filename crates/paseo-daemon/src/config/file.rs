//! What `config.json` can say. Any other name in it is a mistake, so that a typing error does not
//! go unnoticed. All of Paseo's settings are here, also those that this daemon does not use yet.

use std::path::Path;

use anyhow::{Context, anyhow, ensure};
use serde_json::{Map, Value};

use super::providers::{self, BUILT_IN};
use super::shape::Shape::{
    Address, AllOr, Any, Count, Filled, Group, Kinds, Like, List, Named, Number, OneOf, Only, Open,
    OrNull, Some as OneOrMore, Switch, Text, Trimmed, Whole, With,
};
use super::shape::{Mistakes, Shape, field, needed};
use crate::adapters::{files, folder};

/// The longest time that Node.js can wait, in milliseconds.
const LONGEST: f64 = 2_147_483_647.0;
const UNLIMITED: f64 = f64::INFINITY;

const ALL: Shape = Group(&[
    field("$schema", Text),
    field("version", Only(1)),
    field("daemon", DAEMON),
    field("app", Group(&[field("baseUrl", Text)])),
    field(
        "providers",
        Group(&[field("local", Group(&[field("modelsDir", Filled)]))]),
    ),
    field(
        "pluginRegistries",
        Named(&Text, &Open(&[needed("authorization", Filled)])),
    ),
    field("pluginsEnabled", Switch),
    field("plugins", Named(&PLUGIN_ID, &PLUGIN)),
    field(
        "worktrees",
        Group(&[field("root", Filled), field("servicePorts", PORTS)]),
    ),
    field("agents", AGENTS),
    field("features", FEATURES),
    field("log", LOG),
]);

const DAEMON: Shape = Group(&[
    field("listen", Text),
    field("hostnames", AllOr(&List(&Text))),
    field("allowedHosts", AllOr(&List(&Text))),
    field("trustedProxies", AllOr(&List(&Text))),
    field(
        "mcp",
        Open(&[field("enabled", Switch), field("injectIntoAgents", Switch)]),
    ),
    field(
        "tools",
        Group(&[
            field("enabled", Switch),
            field(
                "groups",
                Group(&[
                    field("orchestration", Switch),
                    field("schedules", Switch),
                    field("changeRequests", Switch),
                    field("browser", Switch),
                ]),
            ),
        ]),
    ),
    field("usage", Open(&[field("enabled", Switch)])),
    field("browserTools", Open(&[field("enabled", Switch)])),
    field(
        "git",
        Group(&[
            field("maxProcessesPerSecond", Count(UNLIMITED)),
            field("maxProcessConcurrency", Count(UNLIMITED)),
        ]),
    ),
    field("autoArchiveAfterMerge", Switch),
    field("enableTerminalAgentHooks", Switch),
    field("appendSystemPrompt", Text),
    field("terminalProfiles", List(&TERMINAL_PROFILE)),
    field("agentProfiles", List(&AGENT_PROFILE)),
    field("cors", Group(&[field("allowedOrigins", List(&Text))])),
    field(
        "relay",
        Group(&[
            field("enabled", Switch),
            field("requireProtectedSecurity", Switch),
            field("endpoint", Text),
            field("publicEndpoint", Text),
            field("useTls", Switch),
            field("publicUseTls", Switch),
        ]),
    ),
    // Paseo does not use these any more.
    field(
        "serviceProxy",
        Group(&[
            field("enabled", Switch),
            field("listen", Text),
            field("publicBaseUrl", Address),
        ]),
    ),
    field("auth", Group(&[field("password", With(&Text, check_hash))])),
    field(
        "mcpServer",
        Group(&[
            field("enabled", Switch),
            field("tunnelProviderId", OrNull(&Filled)),
            field("publicUrl", OrNull(&Address)),
            field(
                "auth",
                Group(&[
                    field("bearerTokens", Switch),
                    field("oauth", Switch),
                    field("defaultPermissions", List(&PERMISSION)),
                ]),
            ),
        ]),
    ),
]);

/// The form that the password is saved in.
fn check_hash(found: &Value, mistakes: &mut Mistakes) {
    let hash = found.as_str().unwrap_or_default();
    let rest = ["$2a$", "$2b$", "$2y$"].iter();
    let rest = rest.filter_map(|kind| hash.strip_prefix(kind)).next();
    let is_right = rest
        .and_then(|rest| rest.split_once('$'))
        .is_some_and(|(cost, rest)| {
            let is_known = |byte: u8| byte.is_ascii_alphanumeric() || b"./".contains(&byte);
            cost.len() == 2
                && cost.bytes().all(|byte| byte.is_ascii_digit())
                && rest.len() == 53
                && rest.bytes().all(is_known)
        });
    if !is_right {
        mistakes.add("Expected a bcrypt hash");
    }
}

/// Of `correct-password`, for tests.
#[cfg(test)]
pub const HASH: &str = "$2b$12$OLxyuuP9uLK30Uzc4wQX0O6liuU/Q1t5P2b0Ebf36mULvpVK3DRZW";

const PERMISSION: Shape = OneOf(&[
    "daemon.read",
    "daemon.manage",
    "tunnel.manage",
    "access.manage",
    "workspace.read",
    "workspace.write",
    "workspace.manage",
    "automation.manage",
    "hub.execute",
]);

const TERMINAL_PROFILE: Shape = Open(&[
    needed("id", Text),
    needed("name", Text),
    needed("command", Text),
    field("args", List(&Text)),
    field("icon", Text),
]);

const AGENT_PROFILE: Shape = Open(&[
    needed("id", Text),
    needed("name", Text),
    field("icon", Text),
    field("color", Text),
    needed("provider", Text),
    field("model", Text),
    field("modeId", Text),
    field("thinkingOptionId", Text),
    field("featureValues", Named(&Text, &Any)),
    field("options", Named(&Text, &Any)),
    field("systemPrompt", Text),
    field("notes", Text),
]);

const PLUGIN_ID: Shape = Like("/^[a-z][a-z0-9-]*$/", providers::is_id);

const PLUGIN: Shape = Kinds(
    "source",
    &[(
        "directory",
        Group(&[
            needed("source", Any),
            needed("path", Filled),
            field("enabled", Switch),
            field("required", Switch),
        ]),
    )],
);

const PORTS: Shape = With(
    &Group(&[
        field(
            "range",
            Like(r"/^(\d{1,5})-(\d{1,5})$/", |text| ports(text).is_some()),
        ),
        field("portScript", Trimmed),
    ]),
    |found, mistakes| {
        let range = found.get("range").and_then(Value::as_str);
        if range.is_none() && found.get("portScript").is_none() {
            mistakes.add("Expected range or portScript");
        }
        let right = |(start, end)| start >= 1 && end <= 65_535 && start <= end;
        let range = range.filter(|range| !range.trim().is_empty());
        if range.is_some_and(|range| !ports(range).is_some_and(right)) {
            mistakes.add("Expected an inclusive TCP port range from 1-65535");
        }
    },
);

/// The two numbers of a range. They can still be wrong.
fn ports(range: &str) -> Option<(u32, u32)> {
    let (start, end) = range.trim().split_once('-')?;
    let number = |text: &str| {
        let is_number = (1..=5).contains(&text.len()) && text.bytes().all(|c| c.is_ascii_digit());
        text.parse().ok().filter(|_| is_number)
    };
    Some((number(start)?, number(end)?))
}

const AGENTS: Shape = Group(&[
    field(
        "providers",
        With(&Named(&Text, &PROVIDER), |found, mistakes| {
            for (id, provider) in found.as_object().into_iter().flatten() {
                check_provider(id, provider, mistakes);
            }
        }),
    ),
    field("idleRuntimeCleanup", Switch),
    field("resumeOnStartup", Switch),
    field("resumePrompt", Text),
    field("catalogRefreshTimeoutMs", Count(LONGEST)),
    field(
        "metadataGeneration",
        Group(&[
            field(
                "providers",
                List(&Group(&[
                    needed("provider", Filled),
                    field("model", Filled),
                    field("thinkingOptionId", Filled),
                ])),
            ),
            field("instructions", Text),
        ]),
    ),
    field("skills", Group(&[field("selection", SKILLS)])),
]);

const SKILLS: Shape = Kinds(
    "mode",
    &[
        ("all", Group(&[needed("mode", Any)])),
        (
            "custom",
            Group(&[needed("mode", Any), needed("skills", List(&Text))]),
        ),
    ],
);

const MODEL: Shape = Open(&[
    needed("id", Filled),
    needed("label", Filled),
    field("description", Text),
    field("isDefault", Switch),
    field(
        "thinkingOptions",
        List(&Open(&[
            needed("id", Text),
            needed("label", Text),
            field("description", Text),
            field("isDefault", Switch),
        ])),
    ),
]);

const PROVIDER: Shape = Open(&[
    field("extends", Text),
    field("label", Text),
    field("description", Text),
    field("command", OneOrMore(&Filled)),
    field("env", Named(&Text, &Text)),
    field("options", Named(&Text, &Any)),
    field("params", Named(&Text, &Any)),
    field("models", List(&MODEL)),
    field("additionalModels", List(&MODEL)),
    field("shownModels", List(&Text)),
    field("disallowedTools", List(&Text)),
    field(
        "paseoTools",
        Open(&[
            field("enabled", Switch),
            field("disabledTools", List(&Text)),
        ]),
    ),
    field("enabled", Switch),
    field("order", Number),
]);

/// A provider as older versions of Paseo wrote it.
const OLDER_PROVIDER: Shape = Open(&[
    field(
        "command",
        Kinds(
            "mode",
            &[
                ("default", Any),
                ("append", Open(&[field("args", List(&Text))])),
                ("replace", Open(&[needed("argv", OneOrMore(&Filled))])),
            ],
        ),
    ),
    field("env", Named(&Text, &Text)),
    field("disallowedTools", List(&Text)),
]);

fn check_provider(id: &str, provider: &Value, mistakes: &mut Mistakes) {
    let text = |name: &str| provider[name].as_str().filter(|text| !text.is_empty());
    let base = text("extends");
    mistakes.within(id, |mistakes| {
        if !providers::is_id(id) {
            mistakes.add(format_args!(
                "Provider ID \"{id}\" must match /^[a-z][a-z0-9-]*$/."
            ));
        }
        let Some(base) = base else { return };
        if !BUILT_IN.contains(&id) && text("label").is_none() {
            mistakes.within("label", |mistakes| {
                mistakes.add(format_args!("Custom provider \"{id}\" must declare label."));
            });
        }
        if base != providers::ACP && !BUILT_IN.contains(&base) {
            mistakes.within("extends", |mistakes| {
                mistakes.add(format_args!(
                    "Provider \"{id}\" extends unknown provider \"{base}\"."
                ));
            });
        }
        if base == providers::ACP && provider.get("command").is_none() {
            mistakes.within("command", |mistakes| {
                mistakes.add(format_args!(
                    "Provider \"{id}\" extending \"acp\" must declare command."
                ));
            });
        }
    });
}

const FEATURES: Shape = Group(&[
    field(
        "dictation",
        Group(&[field("enabled", Switch), field("stt", HEARING)]),
    ),
    field(
        "voiceMode",
        Group(&[
            field("enabled", Switch),
            field(
                "llm",
                Group(&[field("provider", Text), field("model", Filled)]),
            ),
            field("stt", HEARING),
            field(
                "turnDetection",
                Group(&[field(
                    "provider",
                    With(&Text, |found, mistakes| {
                        OneOf(&["openai", "local"]).check(Some(found), mistakes);
                    }),
                )]),
            ),
            field("tts", SPEAKING),
        ]),
    ),
    field(
        "webUi",
        Group(&[field("enabled", Switch), field("distDir", Filled)]),
    ),
]);

const HEARING: Shape = Kinds(
    "provider",
    &[
        (
            "local",
            Group(&[
                needed("provider", Any),
                field("model", Filled),
                field("language", Trimmed),
            ]),
        ),
        (
            "openai",
            Group(&[
                needed("provider", Any),
                field("apiKey", Trimmed),
                field("baseUrl", Trimmed),
                field("model", Filled),
                field("language", Trimmed),
                field("confidenceThreshold", Number),
            ]),
        ),
    ],
);

const SPEAKING: Shape = Kinds(
    "provider",
    &[
        (
            "local",
            Group(&[
                needed("provider", Any),
                field("model", Filled),
                field("speakerId", Whole),
                field("speed", Number),
            ]),
        ),
        (
            "openai",
            Group(&[
                needed("provider", Any),
                field("apiKey", Trimmed),
                field("baseUrl", Trimmed),
                field("model", Filled),
                field("voice", Trimmed),
            ]),
        ),
    ],
);

const LEVEL: Shape = OneOf(&["trace", "debug", "info", "warn", "error", "fatal"]);
const FORMAT: Shape = OneOf(&["pretty", "json"]);

const LOG: Shape = Group(&[
    field("level", LEVEL),
    field("format", FORMAT),
    field(
        "console",
        Group(&[field("level", LEVEL), field("format", FORMAT)]),
    ),
    field(
        "file",
        Group(&[
            field("level", LEVEL),
            field("path", Filled),
            field(
                "rotate",
                Group(&[
                    field("maxSize", Filled),
                    field("maxFiles", Count(UNLIMITED)),
                ]),
            ),
        ]),
    ),
]);

/// `None` if there is no such file.
pub fn open(path: &Path) -> anyhow::Result<Option<Value>> {
    let text = files::read_optional(path);
    let text = text.map_err(|error| {
        let why = folder::unread(&error, path);
        anyhow!("[Config] Failed to read {}: {why}", path.display())
    })?;
    let Some(text) = text else { return Ok(None) };
    let read = serde_json::from_str(text.trim_start_matches('\u{feff}'));
    let mut saved = read.with_context(|| format!("[Config] Invalid JSON in {}", path.display()))?;
    let mistakes = mistakes(&saved);
    ensure!(
        mistakes.is_empty(),
        "[Config] Invalid config in {}:{mistakes}",
        path.display()
    );
    make_whole(&mut saved);
    Ok(Some(saved))
}

/// Writes only what can be read again.
pub fn save(path: &Path, settings: &Value) -> anyhow::Result<()> {
    let mistakes = mistakes(settings);
    ensure!(
        mistakes.is_empty(),
        "[Config] Invalid config to save:{mistakes}"
    );
    Ok(files::write_private(path, format!("{settings:#}\n"))?)
}

fn mistakes(saved: &Value) -> Mistakes {
    let mut saved = saved.clone();
    follow_older_speech(&mut saved);
    if let Some(providers) = saved.pointer_mut("/agents/providers") {
        follow_older_providers(providers);
    }
    let mut mistakes = Mistakes::default();
    ALL.check(Some(&saved), &mut mistakes);
    mistakes
}

/// Older versions of Paseo had the settings for speech in other places, and with more fields.
fn follow_older_speech(saved: &mut Value) {
    let older = saved.pointer_mut("/providers");
    let older = older.and_then(Value::as_object_mut).map(|providers| {
        if let Some(Value::Object(local)) = providers.get_mut("local") {
            local.shift_remove("autoDownload");
        }
        providers.shift_remove("openai")
    });
    let older = older.flatten().filter(Value::is_object);
    for (place, kind) in [
        ("/features/dictation/stt", "stt"),
        ("/features/voiceMode/stt", "stt"),
        ("/features/voiceMode/tts", "tts"),
    ] {
        if let Some(Value::Object(speech)) = saved.pointer_mut(place) {
            follow_older_one(speech, kind, older.as_ref());
        }
    }
    if let Some(Value::String(provider)) =
        saved.pointer_mut("/features/voiceMode/turnDetection/provider")
    {
        *provider = provider.trim().to_lowercase();
    }
}

fn follow_older_one(speech: &mut Map<String, Value>, kind: &str, older: Option<&Value>) {
    let provider = speech
        .get("provider")
        .filter(|provider| !provider.is_null());
    let provider = match provider {
        Some(Value::String(provider)) => provider.trim().to_lowercase().into(),
        Some(other) => other.clone(),
        None => Value::from("local"),
    };
    let ignored: &[&str] = match (kind, provider.as_str()) {
        ("stt", Some("local")) => &["confidenceThreshold"],
        ("tts", Some("local")) => &["voice"],
        ("tts", Some("openai")) => &["speakerId", "speed"],
        _ => &[],
    };
    for name in ignored {
        speech.shift_remove(*name);
    }
    if let Some(older) = older.filter(|_| provider == "openai") {
        for name in ["apiKey", "baseUrl"] {
            let shared = older[kind].get(name).or_else(|| older.get(name));
            if let Some(shared) = shared.filter(|_| !speech.contains_key(name)) {
                speech.insert(name.into(), shared.clone());
            }
        }
    }
    speech.insert("provider".into(), provider);
}

/// Leaves out the providers that an older version of Paseo wrote, if they are all right. Otherwise
/// they are measured like the others.
fn follow_older_providers(providers: &mut Value) {
    let Value::Object(providers) = providers else {
        return;
    };
    for (id, provider) in &mut *providers {
        providers::follow_plugin(id, provider);
    }
    let is_older = |provider: &Value| provider["command"]["mode"].is_string();
    let mut wrong = Mistakes::default();
    for provider in providers.values().filter(|provider| is_older(provider)) {
        OLDER_PROVIDER.check(Some(provider), &mut wrong);
    }
    if wrong.is_empty() {
        for provider in providers.values_mut().filter(|provider| is_older(provider)) {
            *provider = Map::new().into();
        }
    }
}

/// JavaScript does not tell 3.0 from 3.
fn make_whole(value: &mut Value) {
    match value {
        Value::Number(number) if !number.is_i64() && !number.is_u64() => {
            let whole = number.as_f64().map(|number| number as i64);
            if let Some(whole) = whole.filter(|whole| number.as_f64() == Some(*whole as f64)) {
                *value = whole.into();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(make_whole),
        Value::Object(fields) => fields.values_mut().for_each(make_whole),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_password_has_to_be_hashed() {
        let of = |password| found(json!({ "daemon": { "auth": { "password": password } } }));
        assert_eq!(of(json!(HASH)), [""; 0]);
        let wrong = "daemon.auth.password: Expected a bcrypt hash";
        let other = HASH.replace("$2b$", "$2x$");
        let long = format!("{HASH}a");
        for password in [
            "",
            "plain",
            &other,
            &HASH[1..],
            &long,
            &HASH.replace('/', "-"),
        ] {
            assert_eq!(of(json!(password)), [wrong]);
        }
        let number = "daemon.auth.password: Invalid input: expected string, received number";
        assert_eq!(of(json!(1)), [number]);
        assert_eq!(
            found(json!({ "daemon": { "auth": { "token": "a" } } })),
            ["daemon.auth: Unrecognized key: \"token\""]
        );
    }

    fn found(saved: Value) -> Vec<String> {
        let mistakes = mistakes(&saved).to_string();
        let lines = mistakes.lines().skip(1);
        lines
            .map(|line| line.trim_start_matches("  - ").to_owned())
            .collect()
    }

    #[test]
    fn every_mistake_is_named_with_its_place() {
        let saved = json!({
            "deamon": {},
            "daemon": {
                "listen": 6767,
                "relay": { "enable": true, "endpont": "" },
                "git": { "maxProcessConcurrency": 0, "maxProcessesPerSecond": 1.5 },
                "cors": { "allowedOrigins": ["https://a.example", null] },
                "serviceProxy": { "publicBaseUrl": "a" },
            },
            "log": { "level": "loud" },
            "agents": { "skills": { "selection": { "mode": "some" } } },
        });
        assert_eq!(
            found(saved),
            [
                "daemon.listen: Invalid input: expected string, received number",
                "daemon.git.maxProcessesPerSecond: Invalid input: expected int, received number",
                "daemon.git.maxProcessConcurrency: Too small: expected number to be >0",
                "daemon.cors.allowedOrigins.1: Invalid input: expected string, received null",
                "daemon.relay: Unrecognized keys: \"enable\", \"endpont\"",
                "daemon.serviceProxy.publicBaseUrl: Invalid URL",
                "agents.skills.selection.mode: Invalid discriminator value. Expected 'all' | 'custom'",
                "log.level: Invalid option: expected one of \"trace\"|\"debug\"|\"info\"|\"warn\"|\"error\"|\"fatal\"",
                ": Unrecognized key: \"deamon\"",
            ]
        );
        assert_eq!(
            found(json!([])),
            [": Invalid input: expected object, received array"]
        );
    }

    #[test]
    fn a_provider_has_to_make_sense_as_a_whole() {
        let of = |providers| found(json!({ "agents": { "providers": providers } }));
        let none: [&str; 0] = [];
        assert_eq!(of(json!({ "later": { "enabled": false } })), none);
        let wrong = json!({ "own": { "extends": "acp" }, "Own": { "extends": "x", "label": "X" } });
        assert_eq!(
            of(wrong),
            [
                "agents.providers.own.label: Custom provider \"own\" must declare label.",
                "agents.providers.own.command: Provider \"own\" extending \"acp\" must declare command.",
                "agents.providers.Own: Provider ID \"Own\" must match /^[a-z][a-z0-9-]*$/.",
                "agents.providers.Own.extends: Provider \"Own\" extends unknown provider \"x\".",
            ]
        );
        // As older versions of Paseo wrote them.
        let older = json!({
            "codex": { "command": { "mode": "replace", "argv": ["a"] }, "label": 1 },
            "claude": { "command": { "mode": "append" } },
            "goose": { "extends": "acp", "command": ["goose", "acp"] },
        });
        assert_eq!(of(older), none);
        let wrong = json!({ "codex": { "command": { "mode": "replace" } } });
        assert_eq!(
            of(wrong),
            ["agents.providers.codex.command: Invalid input: expected array, received object"]
        );
    }

    #[test]
    fn older_settings_for_speech_are_still_right_and_keys_are_not_repeated() {
        let saved = json!({
            "providers": {
                "openai": { "apiKey": "secret" },
                "local": { "autoDownload": true },
            },
            "features": {
                "dictation": { "stt": { "confidenceThreshold": "x" } },
                "voiceMode": { "tts": { "provider": " OpenAI", "speed": "x" } },
            },
        });
        assert!(mistakes(&saved).is_empty());
        let wrong = json!({
            "providers": { "openai": { "apiKey": ["secret"] } },
            "features": { "dictation": { "stt": { "provider": "openai" } } },
        });
        assert_eq!(
            found(wrong),
            ["features.dictation.stt.apiKey: Invalid input: expected string, received array"]
        );
    }

    #[test]
    fn a_range_of_ports_has_an_order() {
        let of = |ports| found(json!({ "worktrees": { "servicePorts": ports } })).len();
        assert_eq!(of(json!({ "range": " 3000-4000 " })), 0);
        assert_eq!(of(json!({ "portScript": "x" })), 0);
        for wrong in ["4000-3000", "0-5", "5-65536"] {
            assert_eq!(of(json!({ "range": wrong })), 1);
        }
        assert_eq!(of(json!({ "range": "3000" })), 2);
        assert_eq!(of(json!({})), 1);
    }

    #[test]
    fn whole_numbers_can_have_a_point() {
        let mut saved = json!({ "a": [3.0, 1.5, 1e3], "b": -2 });
        make_whole(&mut saved);
        assert_eq!(saved.to_string(), r#"{"a":[3,1.5,1000],"b":-2}"#);
    }
}
