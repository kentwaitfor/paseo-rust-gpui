//! What is different after the user edited `config.json` while the daemon runs.

use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::adapters::listening::Extra;

use super::{NO_TOOLS, NO_TOOLS_FOR_AGENTS, is_off, is_on, log};

/// What the daemon takes over while it runs: where it is in the file, and in the settings that
/// clients see.
const LIVE: [(&str, &str); 30] = [
    ("daemon.relay.enabled", "relay.enabled"),
    (
        "daemon.relay.requireProtectedSecurity",
        "relay.requireProtectedSecurity",
    ),
    ("daemon.mcp.enabled", "mcp.enabled"),
    ("daemon.mcp.injectIntoAgents", "mcp.injectIntoAgents"),
    ("daemon.tools.enabled", "tools.enabled"),
    (
        "daemon.tools.groups.orchestration",
        "tools.groups.orchestration",
    ),
    ("daemon.tools.groups.schedules", "tools.groups.schedules"),
    (
        "daemon.tools.groups.changeRequests",
        "tools.groups.changeRequests",
    ),
    ("daemon.tools.groups.browser", "tools.groups.browser"),
    ("daemon.usage.enabled", "usage.enabled"),
    ("daemon.browserTools.enabled", "browserTools.enabled"),
    ("daemon.hostnames", "hostnames"),
    ("daemon.cors.allowedOrigins", "cors.allowedOrigins"),
    ("daemon.trustedProxies", "trustedProxies"),
    (
        "daemon.git.maxProcessesPerSecond",
        "git.maxProcessesPerSecond",
    ),
    (
        "daemon.git.maxProcessConcurrency",
        "git.maxProcessConcurrency",
    ),
    ("daemon.autoArchiveAfterMerge", "autoArchiveAfterMerge"),
    (
        "daemon.enableTerminalAgentHooks",
        "enableTerminalAgentHooks",
    ),
    ("daemon.appendSystemPrompt", "appendSystemPrompt"),
    ("daemon.terminalProfiles", "terminalProfiles"),
    ("daemon.agentProfiles", "agentProfiles"),
    ("app.baseUrl", "app.baseUrl"),
    ("agents.idleRuntimeCleanup", "idleRuntimeCleanup"),
    ("agents.resumeOnStartup", "resumeOnStartup"),
    ("agents.resumePrompt", "resumePrompt"),
    ("agents.providers", "providers"),
    ("agents.catalogRefreshTimeoutMs", "catalogRefreshTimeoutMs"),
    ("agents.metadataGeneration", "metadataGeneration"),
    ("agents.skills.selection", "skills.selection"),
    ("pluginsEnabled", "pluginsEnabled"),
];

/// The main address needs a restart, and the others do not.
pub const LISTEN: &str = "daemon.listen";

/// The password is on its own, because no client sees it.
pub const PASSWORD: &str = "daemon.auth.password";

/// Edits of these are no reason for a restart, or are looked at elsewhere. One is an older name of a
/// setting that is live.
const NO_RESTART: [&str; 5] = [
    LISTEN,
    "$schema",
    "version",
    "daemon.allowedHosts",
    PASSWORD,
];

/// These follow each other, so only the one that is different in the file is named.
const LINKED: [&str; 5] = [
    "daemon.mcp.enabled",
    "daemon.mcp.injectIntoAgents",
    "daemon.browserTools.enabled",
    "daemon.tools.enabled",
    "daemon.tools.groups.browser",
];

type Read = dyn Fn(&str) -> Option<String> + Send + Sync;

/// Reads the environment variables and options that the daemon was started with.
#[derive(Clone)]
pub struct Variables(Arc<Read>);

impl Variables {
    pub fn new(read: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Self {
        Self(Arc::new(read))
    }

    pub fn get(&self, name: &str) -> Option<String> {
        (self.0)(name)
    }
}

impl Default for Variables {
    fn default() -> Self {
        Self::new(|_| None)
    }
}

impl fmt::Debug for Variables {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // One of them can be the password.
        f.write_str("Variables")
    }
}

/// The settings in the file that are different now, by path and in order.
#[derive(Debug, Default, PartialEq)]
pub struct Reloaded {
    /// The daemon follows these already.
    pub applied: Vec<String>,
    /// These count after a restart.
    pub need_restart: Vec<String>,
    /// These have no effect, because the daemon was started with a choice of its own.
    pub fixed: Vec<String>,
    /// Whether the daemon has anything to follow.
    pub is_different: bool,
    /// The addresses besides the main one that the daemon has to use now.
    pub more: Vec<Extra>,
}

/// What the file had at different times.
pub struct Files<'a> {
    /// When the daemon started.
    pub at_start: &'a Value,
    /// When the daemon last read or changed it.
    pub known: &'a Value,
    pub now: &'a Value,
}

/// `before` and `after` are the settings that clients can change.
pub fn compare(
    files: &Files<'_>,
    before: &Map<String, Value>,
    after: &Map<String, Value>,
    variables: &Variables,
) -> Reloaded {
    let edited = different(files.known, files.now);
    let choices = fixed(variables);
    let owner = |path: &str| choices.iter().find(|owner| belongs(path, owner));
    let [old, new] = [before, after].map(resolved);
    let applied = LIVE.iter().filter(|(path, place)| {
        let is_edited = || edited.iter().any(|edited| belongs(edited, path));
        owner(path).is_none()
            && (!LINKED.contains(path) || is_edited())
            && at(&old, place) != at(&new, place)
    });
    let need_restart = different(files.at_start, files.now)
        .into_iter()
        .filter(|path| {
            let is_live = LIVE.iter().any(|(live, _)| belongs(path, live));
            !is_live && owner(path).is_none() && !NO_RESTART.contains(&&**path)
        });
    let fixed = edited.iter().filter_map(|path| owner(path));
    Reloaded {
        applied: sorted(applied.map(|(path, _)| (*path).to_owned())),
        need_restart: sorted(need_restart),
        fixed: sorted(fixed.map(|path| (*path).to_owned())),
        is_different: before != after,
        more: Vec::new(),
    }
}

/// The settings with the defaults of the switches for the daemon's tools. Some of them have an
/// older name, and both say the same.
pub fn resolved(chosen: &Map<String, Value>) -> Value {
    let mut all = Value::Object(chosen.clone());
    let is = |path: &str| at(&all, path).and_then(Value::as_bool);
    let are_served = is("mcp.enabled") != Some(false);
    let older = are_served && is("mcp.injectIntoAgents") != Some(false);
    let are_on = is("tools.enabled").unwrap_or(older);
    let group = |name: &str| is(&format!("tools.groups.{name}"));
    let browser = group("browser").or(is("browserTools.enabled")) == Some(true);
    let groups = json!({
        "orchestration": group("orchestration") != Some(false),
        "schedules": group("schedules") != Some(false),
        "changeRequests": group("changeRequests") != Some(false),
        "browser": browser,
    });
    let usage = is("usage.enabled") != Some(false);
    all["tools"] = json!({ "enabled": are_on, "groups": groups });
    all["mcp"] = json!({ "enabled": are_served, "injectIntoAgents": are_on });
    all["browserTools"] = json!({ "enabled": browser });
    all["usage"] = json!({ "enabled": usage });
    all
}

/// The paths for which the start of the daemon decides, whatever the file says. A mistake in a
/// variable does not count.
fn fixed(variables: &Variables) -> Vec<&'static str> {
    let has = |name: &str| variables.get(name).is_some();
    let switches = |name: &str| {
        let text = variables.get(name).unwrap_or_default();
        is_on(text.trim()) || is_off(text.trim())
    };
    let limits = |name: &str| {
        let text = variables.get(name).unwrap_or_default();
        text.trim().parse().is_ok_and(|limit: usize| limit > 0)
    };
    let says = |name: &str| !variables.get(name).unwrap_or_default().trim().is_empty();
    let all = [
        (LISTEN, has("PASEO_LISTEN")),
        ("daemon.mcp.enabled", has(NO_TOOLS)),
        ("daemon.mcp.injectIntoAgents", has(NO_TOOLS_FOR_AGENTS)),
        ("daemon.trustedProxies", says("PASEO_TRUSTED_PROXIES")),
        (
            "daemon.git.maxProcessesPerSecond",
            limits("PASEO_GIT_MAX_PROCESSES_PER_SECOND"),
        ),
        (
            "daemon.git.maxProcessConcurrency",
            limits("PASEO_GIT_MAX_PROCESS_CONCURRENCY") || limits("PASEO_GIT_CONCURRENCY"),
        ),
        ("app.baseUrl", has("PASEO_APP_BASE_URL")),
        (PASSWORD, says("PASEO_PASSWORD")),
        ("daemon.relay.enabled", switches("PASEO_RELAY_ENABLED")),
        ("daemon.relay.endpoint", has("PASEO_RELAY_ENDPOINT")),
        (
            "daemon.relay.publicEndpoint",
            has("PASEO_RELAY_PUBLIC_ENDPOINT"),
        ),
        ("daemon.relay.useTls", switches("PASEO_RELAY_USE_TLS")),
        (
            "daemon.relay.publicUseTls",
            switches("PASEO_RELAY_PUBLIC_USE_TLS"),
        ),
        ("features.webUi.enabled", switches("PASEO_WEB_UI_ENABLED")),
        ("features.webUi.distDir", has("PASEO_WEB_UI_DIST_DIR")),
    ];
    let all = all
        .into_iter()
        .chain(log::fixed(|name| variables.get(name)));
    let chosen = all.filter(|(_, is_chosen)| *is_chosen);
    chosen.map(|(path, _)| path).collect()
}

fn at<'a>(settings: &'a Value, path: &str) -> Option<&'a Value> {
    let found = path
        .split('.')
        .try_fold(settings, |value, name| value.get(name));
    found.filter(|value| !value.is_null())
}

fn belongs(path: &str, owner: &str) -> bool {
    let rest = path.strip_prefix(owner);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

fn sorted(paths: impl Iterator<Item = String>) -> Vec<String> {
    let mut paths: Vec<_> = paths.collect();
    paths.sort();
    paths.dedup();
    paths
}

/// The paths of the single settings that are not the same.
fn different(before: &Value, after: &Value) -> Vec<String> {
    let mut paths = vec![];
    note_different(before, after, String::new(), &mut paths);
    paths
}

fn note_different(before: &Value, after: &Value, path: String, paths: &mut Vec<String>) {
    let empty = Map::new();
    let (old, new) = match (before, after) {
        _ if before == after => return,
        (Value::Object(old), Value::Object(new)) => (old, new),
        (Value::Object(old), _) => (old, &empty),
        (_, Value::Object(new)) => (&empty, new),
        _ => return paths.push(path),
    };
    let added = new.keys().filter(|name| !old.contains_key(*name));
    for name in old.keys().chain(added) {
        let path = match &*path {
            "" => name.clone(),
            path => format!("{path}.{name}"),
        };
        let [old, new] = [old, new].map(|all| all.get(name).unwrap_or(&Value::Null));
        note_different(old, new, path, paths);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::{self, TestFolder};
    use crate::config::{Config, Proxies, Settings, file};

    struct Test {
        folder: TestFolder,
        settings: Settings,
    }

    /// The applied paths, those that need a restart, and those that the start decided.
    type Paths = [Vec<String>; 3];

    impl Test {
        fn new(saved: &Value, set: &'static [(&str, &str)]) -> Self {
            let folder = TestFolder::new();
            let home = folder.0.to_str().unwrap().to_owned();
            let variable = move |name: &str| match name {
                "HOME" => Some("/nowhere".into()),
                "PASEO_HOME" => Some(home.clone()),
                _ => Some(set.iter().find(|(known, _)| *known == name)?.1.into()),
            };
            write(&folder, &saved.to_string());
            let settings = Config::load(&variable).unwrap().settings;
            Self {
                folder,
                settings: settings.with_variables(Variables::new(variable)),
            }
        }

        async fn edit(&self, saved: Value) -> Paths {
            write(&self.folder, &saved.to_string());
            self.reload().await
        }

        async fn reload(&self) -> Paths {
            let found = self.settings.reload().await.unwrap();
            [found.applied, found.need_restart, found.fixed]
        }

        async fn change(&self, patch: Value) {
            let patch = patch.as_object().unwrap().clone();
            self.settings.change(patch).await.unwrap();
        }

        fn chosen(&self, path: &str) -> Value {
            let chosen = resolved(&self.settings.chosen());
            at(&chosen, path).cloned().unwrap_or_default()
        }
    }

    fn write(folder: &TestFolder, text: &str) {
        files::write_private(&folder.0.join("config.json"), text).unwrap();
    }

    fn paths<const N: usize>(all: [&[&str]; N]) -> [Vec<String>; N] {
        all.map(|paths| paths.iter().map(|path| (*path).to_owned()).collect())
    }

    #[tokio::test]
    async fn what_can_change_is_applied_and_the_rest_waits_for_a_restart() {
        let test = Test::new(&json!({ "version": 1 }), &[]);
        assert_eq!(test.reload().await, paths([&[], &[], &[]]));
        let saved = json!({
            "$schema": "new",
            "daemon": {
                "listen": "127.0.0.1:7777",
                "auth": { "password": file::HASH },
                "hostnames": ["a.example"],
                "cors": { "allowedOrigins": ["https://a.example"] },
                "trustedProxies": true,
                "browserTools": { "enabled": true },
                "git": { "maxProcessesPerSecond": 12, "maxProcessConcurrency": 3 },
                "relay": { "enabled": true, "endpoint": "a.example:443", "useTls": true },
            },
            "app": { "baseUrl": "https://after.example" },
        });
        let restart: &[_] = &[
            "daemon.listen",
            "daemon.relay.endpoint",
            "daemon.relay.useTls",
        ];
        let applied: &[_] = &[
            "app.baseUrl",
            "daemon.browserTools.enabled",
            "daemon.cors.allowedOrigins",
            "daemon.git.maxProcessConcurrency",
            "daemon.git.maxProcessesPerSecond",
            "daemon.hostnames",
            "daemon.relay.enabled",
            "daemon.trustedProxies",
        ];
        assert_eq!(test.edit(saved).await, paths([applied, restart, &[]]));
        // They still wait.
        assert_eq!(test.reload().await, paths([&[], restart, &[]]));
        assert_eq!(test.settings.app(), "https://after.example");
        let access = test.settings.access();
        assert!(access.host_names.allow("a.example"));
        assert_eq!(access.origins, ["https://a.example"]);
        assert_eq!(access.proxies, Proxies::All);
        let shown = |path: &str| test.chosen(path);
        assert_eq!(shown("hostnames"), json!(["a.example"]));
        assert_eq!(shown("trustedProxies"), true);
        assert_eq!(test.settings.saved_password().as_deref(), Some(file::HASH));
        assert!(test.settings.wants_relay());
        let limits = test.settings.git();
        assert_eq!((limits.per_second.get(), limits.at_once.get()), (12, 3));
        assert_eq!(
            test.edit(json!({ "version": 1 })).await,
            paths([applied, &[], &[]])
        );
    }

    #[tokio::test]
    async fn switches_go_both_ways() {
        let test = Test::new(&json!({}), &[]);
        for on in [false, true] {
            let saved = json!({ "agents": { "idleRuntimeCleanup": on } });
            let applied = paths([&["agents.idleRuntimeCleanup"], &[], &[]]);
            assert_eq!(test.edit(saved).await, applied);
            assert_eq!(test.settings.stops_idle_agents(), on);
        }
        test.change(json!({ "idleRuntimeCleanup": false })).await;
        assert_eq!(test.reload().await, paths([&[], &[], &[]]));
        assert!(!test.settings.stops_idle_agents());
    }

    #[tokio::test]
    async fn only_the_edited_one_of_linked_switches_is_named() {
        let test = Test::new(&json!({}), &[]);
        let older = json!({ "mcp": { "injectIntoAgents": false } });
        let applied = paths([&["daemon.mcp.injectIntoAgents"], &[], &[]]);
        assert_eq!(test.edit(json!({ "daemon": older })).await, applied);
        assert_eq!(test.chosen("tools.enabled"), false);

        test.change(json!({ "tools": { "enabled": false, "groups": { "browser": true } } }))
            .await;
        let groups = json!({ "orchestration": false, "browser": true });
        let tools = json!({ "enabled": true, "groups": groups });
        let applied: &[_] = &["daemon.tools.enabled", "daemon.tools.groups.orchestration"];
        let saved = json!({ "daemon": { "tools": tools, "mcp": older["mcp"] } });
        assert_eq!(test.edit(saved).await, paths([applied, &[], &[]]));
        test.change(older).await;
        assert_eq!(test.chosen("tools.enabled"), false);
        assert_eq!(test.reload().await, paths([&[], &[], &[]]));
    }

    #[tokio::test]
    async fn what_the_start_decided_stays_and_is_named_once() {
        let test = Test::new(
            &json!({ "version": 1 }),
            &[
                ("PASEO_LISTEN", "127.0.0.1:1"),
                ("PASEO_RELAY_ENABLED", "false"),
                ("PASEO_GIT_CONCURRENCY", "0"),
            ],
        );
        let relay = json!({ "enabled": true, "endpoint": "a.example:443" });
        let git = json!({ "maxProcessConcurrency": 3 });
        let daemon = json!({ "listen": "127.0.0.1:2", "relay": relay, "git": git });
        write(&test.folder, &json!({ "daemon": daemon }).to_string());
        // A change of something else does not hide the edit.
        test.change(json!({ "appendSystemPrompt": "new" })).await;
        let restart: &[_] = &["daemon.relay.endpoint"];
        assert_eq!(
            test.reload().await,
            paths([
                &["daemon.git.maxProcessConcurrency"],
                restart,
                &["daemon.listen", "daemon.relay.enabled"],
            ])
        );
        assert!(!test.settings.wants_relay());
        assert_eq!(test.reload().await, paths([&[], restart, &[]]));
    }

    #[tokio::test]
    async fn the_older_word_for_host_names_is_the_same_setting() {
        let test = Test::new(
            &json!({ "daemon": { "hostnames": ["a"] } }),
            &[("PASEO_HOSTNAMES", "b"), ("PASEO_TRUSTED_PROXIES", "off")],
        );
        let older = json!({ "daemon": { "allowedHosts": ["a"], "trustedProxies": true } });
        let fixed = paths([&[], &[], &["daemon.trustedProxies"]]);
        assert_eq!(test.edit(older).await, fixed);
        let older = json!({ "daemon": { "allowedHosts": [] } });
        let applied = paths([&["daemon.hostnames"], &[], &["daemon.trustedProxies"]]);
        assert_eq!(test.edit(older).await, applied);
        assert_eq!(test.chosen("hostnames"), json!(["b"]));
    }

    #[tokio::test]
    async fn a_proxy_that_is_none_changes_nothing() {
        let test = Test::new(&json!({}), &[]);
        let wrong = json!({ "daemon": { "hostnames": ["a"], "trustedProxies": ["nobody"] } });
        write(&test.folder, &wrong.to_string());
        assert!(test.settings.reload().await.is_err());
        assert!(!test.settings.access().host_names.allow("a"));
    }

    #[tokio::test]
    async fn a_mistake_in_the_file_changes_nothing() {
        let test = Test::new(&json!({}), &[]);
        let before = test.settings.chosen();
        for (text, why) in [
            ("{ no", "[Config] Invalid JSON in"),
            (
                r#"{"agents":{"idleRuntimeCleanup":false},"daemon":{"appendSystemPrompt":1}}"#,
                "\n  - daemon.appendSystemPrompt: Invalid input: expected string, received number",
            ),
            (
                r#"{"agents":{"providers":{"own":{"extends":"codex"}}}}"#,
                "must declare label",
            ),
            (
                r#"{"daemon":{"git":{"maxProcessConcurrency":0}}}"#,
                "daemon.git.maxProcessConcurrency: Too small",
            ),
        ] {
            write(&test.folder, text);
            let error = test.settings.reload().await.unwrap_err().to_string();
            assert!(error.contains(why), "{error}");
            assert_eq!(test.settings.chosen(), before);
        }
    }

    #[tokio::test]
    async fn providers_and_profiles_can_go_away() {
        let test = Test::new(&json!({}), &[]);
        let profile = json!({
            "id": "p", "name": "P", "provider": "codex", "featureValues": { "a": true },
        });
        let own = json!({ "extends": "acp", "label": "Own", "command": ["own"] });
        let saved = json!({
            "daemon": {
                "agentProfiles": [profile],
                "terminalProfiles": [{ "id": "t", "name": "T", "command": "bash" }],
            },
            "agents": { "providers": { "own": own } },
        });
        let applied: &[_] = &[
            "agents.providers",
            "daemon.agentProfiles",
            "daemon.terminalProfiles",
        ];
        assert_eq!(test.edit(saved).await, paths([applied, &[], &[]]));
        assert_eq!(test.chosen("agentProfiles")[0]["options"]["a"], true);
        assert_eq!(test.edit(json!({})).await, paths([applied, &[], &[]]));
        assert_eq!(test.chosen("providers"), json!({}));
        assert_eq!(test.chosen("agentProfiles"), Value::Null);
    }
}
