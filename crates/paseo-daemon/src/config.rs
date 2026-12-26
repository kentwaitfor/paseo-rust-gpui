//! Settings from the environment and `config.json`.

mod access;
mod file;
mod host_names;
mod log;
mod profiles;
mod providers;
mod proxies;
mod relay;
mod reload;
mod removed;
mod settings;
mod shape;
mod started;

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use paseo_core::git::Limits;
use serde::Deserialize;
use serde_json::{Value, json};

pub use self::access::Access;
pub use self::host_names::HostNames;
pub use self::log::{LogFormat, LogLevel, LogPlace, LogStyle};
pub use self::providers::{ModelSettings, ProviderSettings};
pub use self::proxies::Proxies;
pub use self::relay::{RelayPlace, RelaySettings};
pub use self::reload::{LISTEN, PASSWORD, Variables};
pub use self::settings::{Settings, SettingsError, catalog_limit};
pub use self::started::SETTINGS_IN_VARIABLES;
use crate::adapters::files;
use crate::adapters::listening::{self, Address, Extra};

/// The option that turns the tools of the daemon off.
pub const NO_TOOLS: &str = "--no-mcp";
/// The option that keeps them from agents.
pub const NO_TOOLS_FOR_AGENTS: &str = "--no-inject-mcp";
/// Paseo's web app. A new `config.json` lists it, so that the user can take it out.
const WEB_APP: &str = "https://app.paseo.sh";
/// What agents are told to go on with after a restart, unless the user chose other words.
const RESUME: &str = "Resume working.";
const FILE: &str = "config.json";
const DEFAULT_LISTEN: &str = "127.0.0.1:6869";
/// For which `PORT` names another port, as hosting services do.
const DEFAULT_HOST: &str = "127.0.0.1";
/// Where an installed Paseo listens. Two daemons never share an address or a data folder.
const PASEO_PORT: u16 = 6767;
const NOT_OURS: &str = "port 6767 belongs to an installed Paseo";

/// Where the web app is if the user names no other folder: next to the program.
const WEB_FILES: &str = "web-ui";

/// The folders that everything else is found from.
#[derive(Debug)]
pub struct Places {
    /// The user's own folder, for paths that start with `~`.
    pub user_home: PathBuf,
    /// The data folder.
    pub home: PathBuf,
}

impl Places {
    /// `variable` reads one environment variable.
    pub fn find(variable: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let user_home = PathBuf::from(variable("HOME").context("HOME is not set")?);
        let home = match variable("PASEO_HOME") {
            Some(path) => match path.strip_prefix("~/") {
                Some(rest) => user_home.join(rest),
                None => std::path::absolute(path)?,
            },
            None => user_home.join(".paseo-rs"),
        };
        Ok(Self { user_home, home })
    }
}

/// What the commands for the user need of the settings, without those of a running daemon.
pub struct Summary {
    /// The main address, as the user wrote it.
    pub listen: String,
    pub log: PathBuf,
}

impl Summary {
    /// Fails if the file has a mistake.
    pub fn read(home: &Path) -> anyhow::Result<Self> {
        let saved = file::open(&home.join(FILE))?.unwrap_or_default();
        let listen = text_at(&saved, "/daemon/listen");
        let listen = listen.unwrap_or_else(|| DEFAULT_LISTEN.into());
        let main = match listening::is_socket(&listen) {
            true => &*listen,
            false => listen.split(',').next().unwrap_or_default().trim(),
        };
        Ok(Self {
            listen: main.into(),
            log: log_of(home),
        })
    }
}

/// Where the log of a daemon is that was started in the background.
pub fn log_of(home: &Path) -> PathBuf {
    let place = LogPlace::find(home, |_| None);
    place.unwrap_or_else(|_| LogPlace::usual(home)).path
}

#[derive(Debug)]
pub struct Config {
    /// The user's own folder, for paths that start with `~`.
    pub user_home: PathBuf,
    pub home: PathBuf,
    pub listen: Address,
    /// More network addresses. The daemon keeps trying to use them.
    pub more: Vec<Extra>,
    pub server_id: Option<String>,
    pub password: Password,
    /// The folder with the web app that the daemon serves, if it does.
    pub web_app: Option<PathBuf>,
    /// The folder for new worktrees, if the user chose one.
    pub worktrees: Option<PathBuf>,
    /// How many Git commands there may be.
    pub git: Limits,
    pub relay: RelaySettings,
    /// Takes the place of the service that reaches phones, for tests.
    pub push_service: Option<String>,
    /// Offers the test provider.
    pub development: bool,
    /// Paseo's desktop app started this daemon.
    pub desktop: bool,
    /// What clients can see and change.
    pub settings: Settings,
}

/// The password that clients need, and where it was set.
#[derive(Debug, PartialEq)]
pub enum Password {
    None,
    /// Plain text, from `PASEO_PASSWORD`.
    Environment(String),
    /// A bcrypt hash, from `config.json`.
    Saved(String),
}

impl Config {
    /// `variable` reads one environment variable.
    pub fn load(variable: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let Places { user_home, home } = Places::find(&variable)?;
        files::private_folder(&home)?;
        let file = home.join(FILE);
        let saved = saved_settings(&file)?;

        let password = match variable("PASEO_PASSWORD") {
            Some(text) if text.is_empty() => saved_password(&saved),
            Some(text) if text.trim().is_empty() => bail!(
                "PASEO_PASSWORD contains only whitespace. Set a password, or unset PASEO_PASSWORD to run without one."
            ),
            Some(text) => Password::Environment(text.trim().into()),
            None => saved_password(&saved),
        };
        let Resolved {
            settings,
            listen: Listen { main, more },
            relay,
            git,
        } = Resolved::read(file, &saved, &variable)?;
        let listen: Address = main.parse()?;
        if matches!(listen, Address::Network { port, .. } if port == PASEO_PORT) {
            bail!("{NOT_OURS}");
        }
        let settings = settings.with_address(main);
        let web_app = web_app(&home, &saved, &variable)?;
        let worktrees = worktrees(&home, &user_home, &saved);
        for warning in removed::warnings(&saved, &variable) {
            tracing::warn!("{warning}");
        }
        Ok(Self {
            settings,
            user_home,
            home,
            listen,
            more,
            web_app,
            worktrees,
            git,
            relay,
            push_service: variable("PASEO_PUSH_URL"),
            server_id: variable("PASEO_SERVER_ID"),
            password,
            desktop: variable("PASEO_DESKTOP_MANAGED").as_deref() == Some("1"),
            development: variable("PASEO_NODE_ENV").as_deref() == Some("development"),
        })
    }
}

/// What the file and the environment say together. The file can be read again while the daemon runs.
struct Resolved {
    settings: Settings,
    listen: Listen,
    relay: RelaySettings,
    git: Limits,
}

impl Resolved {
    fn read(
        file: PathBuf,
        saved: &Value,
        variable: impl Fn(&str) -> Option<String>,
    ) -> anyhow::Result<Self> {
        let listen = Listen::read(saved, &variable)?;
        providers::read(saved.pointer("/agents/providers"))
            .context("config.json: agents.providers")?;
        let app = variable("PASEO_APP_BASE_URL")
            .or_else(|| text_at(saved, "/app/baseUrl"))
            .unwrap_or_else(|| WEB_APP.into());
        let access = Access::read(saved, &variable)?;
        let relay = RelaySettings::read(saved, &variable)?;
        let git = git_limits(saved, &variable).context("config.json: daemon.git")?;
        let settings = Settings::new(file, saved, app)
            .with_access(access)
            .with_relay(relay.enabled, relay.is_fixed)
            .without_tools(
                variable(NO_TOOLS).is_some(),
                variable(NO_TOOLS_FOR_AGENTS).is_some(),
            )
            .with_git(git);
        Ok(Self {
            settings,
            listen,
            relay,
            git,
        })
    }
}

/// Where the daemon listens, as the user wrote it.
struct Listen {
    main: String,
    more: Vec<Extra>,
}

impl Listen {
    fn read(saved: &Value, variable: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let listen = variable("PASEO_LISTEN")
            .or_else(|| text_at(saved, "/daemon/listen"))
            .or_else(|| Some(format!("{DEFAULT_HOST}:{}", variable("PORT")?)))
            .unwrap_or_else(|| DEFAULT_LISTEN.into());
        let (main, more) = listening::split(&listen)?;
        if more.iter().any(|one| one.port.get() == PASEO_PORT) {
            bail!("{NOT_OURS}");
        }
        Ok(Self {
            main: main.into(),
            more,
        })
    }
}

/// `added` is a list with commas.
fn origins(saved: &Value, added: Option<String>) -> Vec<String> {
    let saved = saved
        .pointer("/daemon/cors/allowedOrigins")
        .and_then(Value::as_array);
    let saved = saved.into_iter().flatten().filter_map(Value::as_str);
    let added = added.unwrap_or_default();
    let added = added.split(',').map(str::trim);
    let all = saved.chain(added).filter(|origin| !origin.is_empty());
    all.map(str::to_owned).collect()
}

/// The folder with the web app. `None` if the daemon does not serve it.
fn web_app(
    home: &Path,
    saved: &Value,
    variable: impl Fn(&str) -> Option<String>,
) -> anyhow::Result<Option<PathBuf>> {
    let chosen = variable("PASEO_WEB_UI_ENABLED").and_then(|text| match text.trim() {
        text if is_on(text) => Some(true),
        text if is_off(text) => Some(false),
        _ => None,
    });
    let saved_choice = saved.pointer("/features/webUi/enabled");
    if !chosen.unwrap_or(saved_choice == Some(&Value::Bool(true))) {
        return Ok(None);
    }
    let folder = variable("PASEO_WEB_UI_DIST_DIR")
        .or_else(|| text_at(saved, "/features/webUi/distDir"))
        .unwrap_or_default();
    Ok(Some(match folder.trim() {
        "" => std::env::current_exe()?.with_file_name(WEB_FILES),
        folder => home.join(folder),
    }))
}

fn worktrees(home: &Path, user_home: &Path, saved: &Value) -> Option<PathBuf> {
    let chosen = text_at(saved, "/worktrees/root")?;
    Some(match chosen.trim() {
        "" => return None,
        "~" => user_home.to_owned(),
        path => match path.strip_prefix("~/") {
            Some(rest) => user_home.join(rest),
            None => home.join(path),
        },
    })
}

fn git_limits(saved: &Value, variable: impl Fn(&str) -> Option<String>) -> anyhow::Result<Limits> {
    let usual = Limits::default();
    let limit = |name: &str, variables: &[&str], usual: NonZeroUsize| {
        let saved = saved.pointer(&format!("/daemon/git/{name}"));
        let saved = saved.map(NonZeroUsize::deserialize).transpose();
        let saved = saved.with_context(|| name.to_owned())?;
        let set = variables.iter().filter_map(|name| variable(name));
        let set = set.filter_map(|text| text.trim().parse().ok()).next();
        anyhow::Ok(set.or(saved).unwrap_or(usual))
    };
    Ok(Limits {
        at_once: limit(
            "maxProcessConcurrency",
            &["PASEO_GIT_MAX_PROCESS_CONCURRENCY", "PASEO_GIT_CONCURRENCY"],
            usual.at_once,
        )?,
        per_second: limit(
            "maxProcessesPerSecond",
            &["PASEO_GIT_MAX_PROCESSES_PER_SECOND"],
            usual.per_second,
        )?,
    })
}

fn is_on(text: &str) -> bool {
    ["1", "true", "yes", "on"].contains(&&*text.to_lowercase())
}

fn is_off(text: &str) -> bool {
    ["0", "false", "no", "off"].contains(&&*text.to_lowercase())
}

fn text_at(saved: &Value, pointer: &str) -> Option<String> {
    saved.pointer(pointer)?.as_str().map(str::to_owned)
}

fn saved_password(saved: &Value) -> Password {
    text_at(saved, "/daemon/auth/password").map_or(Password::None, Password::Saved)
}

/// Reads `config.json`, and writes one with the defaults if there is none.
fn saved_settings(path: &Path) -> anyhow::Result<Value> {
    if let Some(saved) = file::open(path)? {
        return Ok(saved);
    }
    let settings = json!({
        "version": 1,
        "daemon": {
            "listen": DEFAULT_LISTEN,
            "cors": { "allowedOrigins": [WEB_APP] },
            "relay": { "enabled": false },
        },
    });
    files::write_private(path, format!("{settings:#}\n"))?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(settings: &[(&str, &str)], saved: Option<&str>) -> anyhow::Result<Config> {
        let home = std::env::temp_dir().join(format!("paseo-config-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&home)?;
        if let Some(saved) = saved {
            std::fs::write(home.join("config.json"), saved)?;
        }
        let config = Config::load(|name| match name {
            "HOME" => Some("/nowhere".into()),
            "PASEO_HOME" => Some(home.to_str()?.into()),
            _ => settings
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).into()),
        });
        std::fs::remove_dir_all(&home)?;
        config
    }

    #[test]
    fn the_environment_wins_over_the_saved_settings() {
        let hash = file::HASH;
        let saved =
            json!({ "daemon": { "listen": "127.0.0.1:7000", "auth": { "password": hash } } });
        let saved = &*saved.to_string();
        let config = load(&[], Some(saved)).unwrap();
        assert_eq!(config.listen.to_string(), "127.0.0.1:7000");
        assert_eq!(config.password, Password::Saved(hash.into()));
        let settings = [
            ("PASEO_LISTEN", "127.0.0.1:7001"),
            ("PASEO_PASSWORD", "secret"),
        ];
        let config = load(&settings, Some(saved)).unwrap();
        assert_eq!(config.listen.to_string(), "127.0.0.1:7001");
        assert_eq!(config.password, Password::Environment("secret".into()));
    }

    #[test]
    fn the_number_of_git_commands_has_a_limit() {
        let limits = |saved: &str, set: &[(&str, &str)]| {
            let saved = serde_json::from_str(saved).unwrap();
            let find = |name: &str| set.iter().find(|(one, _)| *one == name);
            let limits = git_limits(&saved, |name| Some(find(name)?.1.to_owned())).ok()?;
            Some((limits.at_once.get(), limits.per_second.get()))
        };
        assert_eq!(limits("{}", &[]), Some((8, 64)));
        let saved = r#"{"daemon":{"git":{"maxProcessConcurrency":3,"maxProcessesPerSecond":5}}}"#;
        assert_eq!(limits(saved, &[]), Some((3, 5)));
        let older = ("PASEO_GIT_CONCURRENCY", "2");
        let wrong = ("PASEO_GIT_MAX_PROCESS_CONCURRENCY", "0");
        assert_eq!(limits(saved, &[older, wrong]), Some((2, 5)));
        let newer = ("PASEO_GIT_MAX_PROCESS_CONCURRENCY", "4");
        let starts = ("PASEO_GIT_MAX_PROCESSES_PER_SECOND", "6");
        assert_eq!(limits(saved, &[older, newer, starts]), Some((4, 6)));
        let wrong = r#"{"daemon":{"git":{"maxProcessConcurrency":0}}}"#;
        assert_eq!(limits(wrong, &[]), None);
    }

    #[test]
    fn worktrees_can_be_in_another_folder() {
        let root = |saved: &str| {
            let config = load(&[], Some(saved)).unwrap();
            let root = config.worktrees?;
            let within = root.strip_prefix(&config.home).unwrap_or(&root);
            Some(within.to_str().unwrap().to_owned())
        };
        assert_eq!(root("{}"), None);
        assert_eq!(root(r#"{"worktrees":{"root":" "}}"#), None);
        let cases = [
            ("~/trees", "/nowhere/trees"),
            ("/trees", "/trees"),
            ("trees", "trees"),
        ];
        for (chosen, found) in cases {
            let saved = format!(r#"{{"worktrees":{{"root":"{chosen}"}}}}"#);
            assert_eq!(root(&saved).as_deref(), Some(found));
        }
    }

    #[test]
    fn instructions_for_every_agent_come_from_the_file() {
        assert_eq!(load(&[], None).unwrap().settings.instructions(), "");
        let saved = r#"{"daemon":{"appendSystemPrompt":" Be brief.\n"}}"#;
        assert_eq!(
            load(&[], Some(saved)).unwrap().settings.instructions(),
            "Be brief."
        );
    }

    #[test]
    fn web_pages_are_allowed_by_the_file_and_the_environment() {
        let pages = |settings: &[(&str, &str)], saved| {
            let access = load(settings, saved).unwrap().settings.access();
            access.origins.clone()
        };
        assert_eq!(pages(&[], None), [WEB_APP]);
        let saved = r#"{"daemon":{"cors":{"allowedOrigins":["http://a.example"]}}}"#;
        let more = [("PASEO_CORS_ORIGINS", "http://b.example, ,http://c.example")];
        let all = ["http://a.example", "http://b.example", "http://c.example"];
        assert_eq!(pages(&more, Some(saved)), all);
        assert!(pages(&[], Some("{}")).is_empty());
    }

    #[test]
    fn the_web_app_is_served_only_if_the_user_wants_it() {
        let served = |settings: &[(&str, &str)], saved| {
            let config = load(settings, saved).unwrap();
            config
                .web_app
                .map(|folder| folder.to_string_lossy().into_owned())
        };
        let on = r#"{"features":{"webUi":{"enabled":true,"distDir":"/top/app"}}}"#;
        assert_eq!(served(&[], None), None);
        assert_eq!(served(&[], Some(on)).as_deref(), Some("/top/app"));
        assert_eq!(served(&[("PASEO_WEB_UI_ENABLED", "No")], Some(on)), None);
        let settings = [
            ("PASEO_WEB_UI_ENABLED", "maybe"),
            ("PASEO_WEB_UI_DIST_DIR", " app "),
        ];
        assert!(served(&settings, Some(on)).unwrap().ends_with("/app"));
        assert_eq!(served(&settings, None), None);
        let usual = served(&[("PASEO_WEB_UI_ENABLED", "1")], None);
        assert!(usual.unwrap().ends_with("/web-ui"));
    }

    #[test]
    fn a_port_from_outside_counts_only_if_no_address_was_chosen() {
        let set = [("PORT", "7002")];
        let at = |settings: &[(&str, &str)], saved| {
            load(settings, saved).map(|config| config.listen.to_string())
        };
        assert_eq!(at(&set, Some("{}")).unwrap(), "127.0.0.1:7002");
        let saved = Some(r#"{"daemon":{"listen":"127.0.0.1:7000"}}"#);
        assert_eq!(at(&set, saved).unwrap(), "127.0.0.1:7000");
        let both = [("PORT", "7002"), ("PASEO_LISTEN", "7001")];
        assert_eq!(at(&both, Some("{}")).unwrap(), "127.0.0.1:7001");
        for wrong in ["", "x", "6767"] {
            assert!(at(&[("PORT", wrong)], Some("{}")).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_blank_password_and_the_port_of_an_installed_paseo_are_refused() {
        let listen = load(&[], None).unwrap().listen;
        assert_eq!(listen.to_string(), DEFAULT_LISTEN);
        assert!(load(&[("PASEO_PASSWORD", "  ")], None).is_err());
        assert!(load(&[("PASEO_LISTEN", "127.0.0.1:6767")], None).is_err());
        let several = [("PASEO_LISTEN", "127.0.0.1:7000,127.0.0.1:6767")];
        assert!(load(&several, None).is_err());
        assert!(load(&[], Some("not json")).is_err());
    }
}
