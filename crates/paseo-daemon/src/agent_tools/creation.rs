//! What an agent passes to the tool that creates agents, also in the forms that Paseo had before.

use serde::Deserialize;
use serde_json::{Map, Value, json};

const TITLE: usize = 60;
const NO_MODEL: &str = "provider must be provider/model, for example codex/gpt-5.4";
const UNCLEAR: &str = "provider must be provider or provider/model, for example codex/gpt-5.4";

/// The agent that is asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub title: String,
    pub provider: String,
    pub model: String,
    pub prompt: String,
    pub labels: Map<String, Value>,
    pub background: Option<bool>,
    pub settings: Settings,
    pub detached: bool,
    /// Without a choice, the caller follows an agent that works for it.
    pub follow: Option<bool>,
    pub place: Place,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub mode_id: Option<String>,
    pub thinking_option_id: Option<String>,
    pub features: Option<Map<String, Value>>,
    pub system_prompt: Option<String>,
}

/// Where the agent works. A folder counts from the caller's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// Where the caller works, or a new workspace for the user.
    Usual,
    Current {
        folder: Option<String>,
    },
    Existing {
        workspace: String,
        folder: Option<String>,
    },
    New {
        folder: Option<String>,
    },
}

/// The tools for workspaces whose texts have no spaces around them.
const WORKSPACES: [&str; 4] = [
    "create_workspace",
    "inspect_workspace",
    "rename_workspace",
    "update_workspace",
];

/// What Paseo's checker says about a text besides its schema. Spaces around these do not count.
pub fn mistake(tool: &str, field: &str, text: &mut String) -> Option<&'static str> {
    match (tool, field) {
        ("create_agent", "title" | "provider" | "initialPrompt") => {}
        ("inspect_provider", "provider") => {
            *text = text.trim().to_owned();
            let unclear = text.contains('/') && split(text).is_none();
            return match text.is_empty() {
                true => Some("provider is required"),
                false => unclear.then_some(UNCLEAR),
            };
        }
        (
            tool,
            "workspaceId" | "title" | "worktreeSlug" | "branchName" | "baseBranch" | "branch"
            | "forge",
        ) if WORKSPACES.contains(&tool) => {
            *text = text.trim().to_owned();
            return match (tool, field) {
                _ if !text.is_empty() => None,
                ("rename_workspace", "title") => Some("title is required"),
                ("update_workspace", "title") => Some("title cannot be empty"),
                _ => None,
            };
        }
        _ => return None,
    }
    *text = text.trim().to_owned();
    match field {
        "title" if text.is_empty() => Some("Title is required"),
        "title" if text.encode_utf16().count() > TITLE => {
            Some("Title must be 60 characters or fewer")
        }
        "initialPrompt" if text.is_empty() => Some("initialPrompt is required"),
        "provider" => split(text).is_none().then_some(NO_MODEL),
        _ => None,
    }
}

/// `codex/gpt-5.4`. A model can have more strokes in its name.
pub fn split(text: &str) -> Option<(&str, &str)> {
    let (provider, model) = text.trim().split_once('/')?;
    let (provider, model) = (provider.trim(), model.trim());
    (!provider.is_empty() && !model.is_empty()).then_some((provider, model))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Given {
    title: String,
    provider: String,
    initial_prompt: String,
    labels: Option<Map<String, Value>>,
    background: Option<bool>,
    #[serde(default)]
    settings: Settings,
    workspace_id: Option<String>,
    detached: Option<bool>,
    subscribe: Option<bool>,
}

const COMMON: [&str; 8] = [
    "title",
    "provider",
    "labels",
    "settings",
    "initialPrompt",
    "background",
    "detached",
    "subscribe",
];
/// Fields that only the earlier forms have.
const EARLIER: [&str; 8] = [
    "relationship",
    "workspace",
    "cwd",
    "worktreeName",
    "branchName",
    "baseBranch",
    "refName",
    "githubPrNumber",
];
/// Fields that only the user could give in the earlier forms.
const OF_THE_USER: [&str; 4] = ["cwd", "mode", "thinking", "features"];

/// Reads arguments that fit the tool's schema. The schema lets others pass.
pub fn read(mut given: Map<String, Value>, by_an_agent: bool) -> Result<Asked, String> {
    let worktree = given.get("workspace").map(|it| &it["source"]["kind"]);
    if worktree.is_some_and(|kind| kind == "worktree")
        || EARLIER[3..].iter().any(|name| given.contains_key(*name))
    {
        return Err(
            "Agent worktree placement was removed. Use create_workspace first, then \
             create_agent with workspaceId."
                .into(),
        );
    }
    if !EARLIER.iter().any(|name| given.contains_key(*name)) {
        let mut issues = Issues::default();
        issues.only(&given, &[&COMMON[..], &["workspaceId"]].concat(), &[]);
        issues.check()?;
        let given: Given = from(given.into())?;
        let place = match given.workspace_id.clone() {
            Some(workspace) => Place::Existing {
                workspace,
                folder: None,
            },
            None => Place::Usual,
        };
        let detached = given.detached.unwrap_or_default();
        return asked(given, detached, place);
    }
    let mut issues = Issues::default();
    let (relation, workspace) = (given.get("relationship"), given.get("workspace"));
    if by_an_agent || relation.is_some() {
        let known = [("subagent", &[][..]), ("detached", &[])];
        issues.choice(relation, &["relationship"], &known);
    }
    if by_an_agent || workspace.is_some() {
        issues.workspace(workspace);
    }
    let mut names = [&COMMON[..], &["relationship", "workspace"]].concat();
    if !by_an_agent {
        for name in OF_THE_USER {
            let kind = if name == "features" {
                "record"
            } else {
                "string"
            };
            issues.optional(given.get(name), &[name], kind);
        }
        names.extend(OF_THE_USER);
    }
    issues.only(&given, &names, &[]);
    issues.check()?;
    let relation = given.remove("relationship");
    let workspace = given.remove("workspace");
    let place = if by_an_agent {
        place(&workspace.unwrap_or_default())
    } else {
        renamed(&mut given);
        let folder = given.get("cwd").and_then(text);
        match (&relation, &workspace) {
            (Some(relation), Some(_)) if relation["kind"] == "subagent" => {
                return Err("relationship subagent requires an agent-scoped tool session".into());
            }
            (Some(_), Some(workspace)) => place(workspace),
            (None, None) if folder.as_ref().is_some_and(|it| !it.trim().is_empty()) => {
                Place::New { folder }
            }
            (None, None) => {
                return Err("cwd is required for legacy top-level create_agent calls".into());
            }
            _ => return Err("relationship and workspace must be provided together".into()),
        }
    };
    let detached = relation.is_none_or(|relation| relation["kind"] == "detached");
    asked(from(given.into())?, detached, place)
}

fn asked(given: Given, detached: bool, place: Place) -> Result<Asked, String> {
    let (provider, model) = split(&given.provider).ok_or(NO_MODEL)?;
    Ok(Asked {
        title: given.title,
        provider: provider.into(),
        model: model.into(),
        prompt: given.initial_prompt,
        labels: given.labels.unwrap_or_default(),
        background: given.background,
        settings: given.settings,
        detached,
        follow: given.subscribe,
        place,
    })
}

/// Settings once had fields of their own.
fn renamed(given: &mut Map<String, Value>) {
    let new = [
        ("mode", "modeId"),
        ("thinking", "thinkingOptionId"),
        ("features", "features"),
    ];
    let new: Vec<_> = new
        .into_iter()
        .filter_map(|(old, new)| Some((new, given.remove(old)?)))
        .filter(|(_, value)| value != "")
        .collect();
    let settings = given.entry("settings").or_insert_with(|| json!({}));
    for (name, value) in new {
        settings[name] = value;
    }
}

fn place(workspace: &Value) -> Place {
    let folder = text(&workspace["cwd"]);
    match (&workspace["kind"], text(&workspace["workspaceId"])) {
        (kind, _) if kind == "create" => Place::New {
            folder: text(&workspace["source"]["path"]),
        },
        (_, Some(workspace)) => Place::Existing { workspace, folder },
        _ => Place::Current { folder },
    }
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn from<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}

/// Mistakes that Paseo's schema for the tool does not find, in the form that its checker writes.
#[derive(Default)]
struct Issues(Vec<Value>);

impl Issues {
    fn check(self) -> Result<(), String> {
        match self.0.is_empty() {
            true => Ok(()),
            false => Err(format!("{:#}", Value::from(self.0))),
        }
    }

    fn only(&mut self, given: &Map<String, Value>, known: &[&str], path: &[&str]) {
        let others: Vec<_> = given
            .keys()
            .filter(|name| !known.contains(&&***name))
            .collect();
        if others.is_empty() {
            return;
        }
        let s = if others.len() == 1 { "" } else { "s" };
        let named: Vec<_> = others.iter().map(|name| format!("\"{name}\"")).collect();
        let message = format!("Unrecognized key{s}: {}", named.join(", "));
        self.0.push(json!({
            "code": "unrecognized_keys", "keys": others, "path": path, "message": message,
        }));
    }

    fn optional(&mut self, value: Option<&Value>, path: &[&str], kind: &str) {
        if value.is_some() {
            self.kind(value, path, kind);
        }
    }

    fn kind(&mut self, value: Option<&Value>, path: &[&str], kind: &str) {
        let fits = |value: &Value| match kind {
            "string" => value.is_string(),
            _ => value.is_object(),
        };
        if value.is_some_and(fits) {
            return;
        }
        let received = value.map_or("undefined", super::arguments::kind_of);
        let message = format!("Invalid input: expected {kind}, received {received}");
        self.0.push(json!({
            "expected": kind, "code": "invalid_type", "path": path, "message": message,
        }));
    }

    /// An object whose field `kind` says which other fields it has. Returns that kind.
    fn choice<'a>(
        &mut self,
        value: Option<&Value>,
        path: &[&str],
        known: &[(&'a str, &[&str])],
    ) -> Option<&'a str> {
        let Some(fields) = value.and_then(Value::as_object) else {
            let received = value.map_or("undefined", super::arguments::kind_of);
            let message = format!("Invalid input: expected object, received {received}");
            self.0.push(json!({
                "code": "invalid_type", "expected": "object", "path": path, "message": message,
            }));
            return None;
        };
        let kinds: Vec<_> = known.iter().map(|(kind, _)| *kind).collect();
        let kind = fields.get("kind");
        let Some((kind, names)) = known.iter().find(|(known, _)| kind == Some(&json!(known)))
        else {
            let quoted: Vec<_> = kinds.iter().map(|kind| format!("'{kind}'")).collect();
            let quoted = quoted.join(" | ");
            let at = [path, &["kind"]].concat();
            self.0.push(json!({
                "code": "invalid_union",
                "errors": [],
                "note": "No matching discriminator",
                "discriminator": "kind",
                "options": kinds,
                "path": at,
                "message": format!("Invalid discriminator value. Expected {quoted}"),
            }));
            return None;
        };
        if *kind == "existing" {
            self.id(fields.get("workspaceId"));
        }
        for name in names.iter().filter(|name| **name != "source") {
            self.optional(fields.get(*name), &[path, &[*name]].concat(), "string");
        }
        if *kind == "create" {
            let known = [("directory", &["path"][..])];
            self.choice(fields.get("source"), &["workspace", "source"], &known);
        }
        let required = (*kind == "existing").then_some("workspaceId");
        let names: Vec<_> = names
            .iter()
            .copied()
            .chain(["kind"])
            .chain(required)
            .collect();
        self.only(fields, &names, path);
        Some(kind)
    }

    fn workspace(&mut self, value: Option<&Value>) {
        let known = [
            ("current", &["cwd"][..]),
            ("existing", &["cwd"]),
            ("create", &["source"]),
        ];
        self.choice(value, &["workspace"], &known);
    }

    fn id(&mut self, value: Option<&Value>) {
        let path = ["workspace", "workspaceId"];
        self.kind(value, &path, "string");
        if value.is_some_and(|value| value == "") {
            self.0.push(json!({
                "origin": "string",
                "code": "too_small",
                "minimum": 1,
                "inclusive": true,
                "path": path,
                "message": "Too small: expected string to have >=1 characters",
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_with(more: Value, by_an_agent: bool) -> Result<Asked, String> {
        let mut given = json!({
            "title": "Child", "provider": "codex/a/b", "initialPrompt": "Go",
        });
        let fields = given.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        read(fields.clone(), by_an_agent)
    }

    #[test]
    fn an_agent_can_ask_in_the_new_and_the_earlier_form() {
        let ask = |more| read_with(more, true).unwrap();
        let usual = ask(json!({ "detached": false }));
        assert_eq!((&*usual.provider, &*usual.model), ("codex", "a/b"));
        assert_eq!(
            (usual.detached, usual.follow, usual.place),
            (false, None, Place::Usual)
        );
        let place = ask(json!({ "workspaceId": "w", "detached": true }));
        let there = |folder: Option<&str>| Place::Existing {
            workspace: "w".into(),
            folder: folder.map(str::to_owned),
        };
        assert_eq!((place.detached, place.place), (true, there(None)));

        let earlier = |kind: &str, workspace: Value| {
            let asked = json!({ "relationship": { "kind": kind }, "workspace": workspace });
            let asked = ask(asked);
            (asked.detached, asked.place)
        };
        let folder = Some("sub".to_owned());
        assert_eq!(
            earlier("subagent", json!({ "kind": "current", "cwd": "sub" })),
            (
                false,
                Place::Current {
                    folder: folder.clone()
                }
            )
        );
        assert_eq!(
            earlier(
                "detached",
                json!({ "kind": "existing", "workspaceId": "w", "cwd": "sub" })
            ),
            (true, there(Some("sub")))
        );
        let source = json!({ "kind": "directory", "path": "sub" });
        assert_eq!(
            earlier("detached", json!({ "kind": "create", "source": source })),
            (true, Place::New { folder })
        );
        let only_folder = read_with(json!({ "cwd": "sub" }), true).unwrap_err();
        assert!(
            only_folder.contains("Unrecognized key: \\\"cwd\\\""),
            "{only_folder}"
        );
    }

    #[test]
    fn the_user_can_ask_with_a_folder_only() {
        let ask = |more| read_with(more, false);
        let asked = ask(json!({
            "cwd": "/a", "mode": "auto", "thinking": "", "settings": { "modeId": "x", "features": {} },
        }));
        let asked = asked.unwrap();
        let folder = Some("/a".to_owned());
        assert_eq!((asked.detached, asked.place), (true, Place::New { folder }));
        assert_eq!(asked.settings.mode_id.as_deref(), Some("auto"));
        assert_eq!(asked.settings.thinking_option_id, None);

        let current = json!({ "kind": "current" });
        for (more, error) in [
            (
                json!({ "cwd": " " }),
                "cwd is required for legacy top-level create_agent calls",
            ),
            (
                json!({ "relationship": { "kind": "detached" } }),
                "relationship and workspace must be provided together",
            ),
            (
                json!({ "relationship": { "kind": "subagent" }, "workspace": current }),
                "relationship subagent requires an agent-scoped tool session",
            ),
            (
                json!({ "workspace": { "source": { "kind": "worktree" } } }),
                "Agent worktree placement was removed. Use create_workspace first, then \
                 create_agent with workspaceId.",
            ),
        ] {
            assert_eq!(ask(more).unwrap_err(), error);
        }
    }

    #[test]
    fn names_and_messages_have_words_in_them() {
        let find = |field, text: &str| {
            let mut text = text.to_owned();
            (mistake("create_agent", field, &mut text), text)
        };
        assert_eq!(find("title", " a ").1, "a");
        assert_eq!(find("title", "  ").0, Some("Title is required"));
        assert_eq!(find("title", &"x".repeat(60)).0, None);
        assert!(find("title", &"x".repeat(61)).0.is_some());
        assert!(find("initialPrompt", "\n").0.is_some());
        for provider in ["codex", "codex/", "/x", " / "] {
            assert_eq!(find("provider", provider).0, Some(NO_MODEL));
        }
        assert_eq!(find("workspaceId", " a "), (None, " a ".into()));

        let find = |text: &str| mistake("inspect_provider", "provider", &mut text.to_owned());
        assert_eq!(find(" "), Some("provider is required"));
        assert_eq!((find("codex"), find("codex/a")), (None, None));
        assert_eq!((find("codex/"), find("/a")), (Some(UNCLEAR), Some(UNCLEAR)));
    }
}
