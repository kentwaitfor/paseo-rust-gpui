//! Paseo's plugin for OpenCode. It is Paseo's own file, letter by letter: both daemons keep it in
//! the same folder of the user's settings, and would replace each other's otherwise.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use url::Url;

use super::super::child::lock;
use super::super::files::write_private;
use crate::providers::ProviderError;

/// The plugin for OpenCode 1.
const FIRST: &[u8] = include_bytes!("plugin/version-1.mjs");
const PLUGIN: &[u8] = include_bytes!("plugin/server.js");
/// What the plugin remembers while OpenCode loads it again.
const STATE: &[u8] = include_bytes!("plugin/state.mjs");
/// The plugin's folder among the user's settings for OpenCode.
const MANAGED: &str = "plugins/paseo-managed-bridge";
/// How long another daemon may take to write the first file of the folder.
const WAIT_LIMIT: Duration = Duration::from_millis(2500);
const WAIT_AGAIN: Duration = Duration::from_millis(25);

/// Settings that are handed to OpenCode when it starts.
pub const CONTENT: &str = "OPENCODE_CONFIG_CONTENT";

fn about(name: &str) -> String {
    let about = json!({
        "name": name,
        "private": true,
        "type": "module",
        "exports": { "./server": "./server.js" },
    });
    about.to_string()
}

fn write(path: &Path, content: impl AsRef<[u8]>) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    write_private(path, content)
}

fn digest(content: &[u8]) -> String {
    let digest = Sha256::digest(content);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Puts the plugin for OpenCode 1 in the daemon's own folder. Paseo does so at every start, whether
/// OpenCode is there or not. This daemon works only with OpenCode 2 and does not use the file.
pub fn unpack_first(home: &Path) -> io::Result<()> {
    let name = format!("runtime/opencode/paseo-{}.mjs", digest(FIRST));
    write(&home.join(name), FIRST)
}

/// Keeps the plugin in the daemon's own folder, and returns where.
pub fn unpack(home: &Path) -> io::Result<PathBuf> {
    let folder = home.join(format!("runtime/opencode/paseo-v2-{}", digest(PLUGIN)));
    write(&folder.join("server.js"), PLUGIN)?;
    write(&folder.join("state.mjs"), STATE)?;
    write(&folder.join("package.json"), about("paseo-opencode-bridge"))?;
    Ok(folder)
}

/// Where the user's settings for OpenCode are.
pub fn settings_folder(variable: impl Fn(&str) -> Option<String>) -> PathBuf {
    if let Some(folder) = variable("OPENCODE_CONFIG_DIR") {
        return folder.into();
    }
    let settings = variable("XDG_CONFIG_HOME").map(PathBuf::from);
    let usual = || PathBuf::from(variable("HOME").unwrap_or_default()).join(".config");
    settings.unwrap_or_else(usual).join("opencode")
}

/// Whether a daemon put the plugin among the user's settings.
pub fn is_installed(settings: &Path) -> bool {
    let folder = settings.join(MANAGED);
    let is_ours = fs::read_to_string(folder.join("package.json")).is_ok_and(|text| is_ours(&text));
    is_ours && fs::metadata(folder.join("server.js")).is_ok_and(|file| file.len() > 0)
}

fn is_ours(text: &str) -> bool {
    let about: Value = serde_json::from_str(text).unwrap_or_default();
    about["name"] == "paseo-managed-bridge"
        && about["private"] == true
        && about["type"] == "module"
        && about["exports"]["./server"] == "./server.js"
}

/// Puts the plugin among the user's settings. Nothing else there changes, and a folder of somebody
/// else with the same name stays as it is.
pub fn install(settings: &Path) -> Result<(), ProviderError> {
    static ALONE: Mutex<()> = Mutex::new(());
    let _alone = lock(&ALONE);
    let folder = settings.join(MANAGED);
    let broken = |error: io::Error| {
        ProviderError(format!(
            "Cannot install OpenCode bridge at {}: {error}",
            folder.display()
        ))
    };
    if let Some(above) = folder.parent() {
        fs::create_dir_all(above).map_err(broken)?;
    }
    let list = folder.join("package.json");
    match fs::create_dir(&folder) {
        Ok(()) => write(&list, about("paseo-managed-bridge")).map_err(broken)?,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            if !is_ours(&wait_for(&list).map_err(broken)?) {
                return Err(ProviderError(format!(
                    "Cannot install OpenCode bridge: {} is not managed by Paseo",
                    folder.display()
                )));
            }
        }
        Err(error) => return Err(broken(error)),
    }
    let read = |path: &Path| match fs::read(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    };
    let state = folder.join("state.mjs");
    match read(&state).map_err(broken)? {
        None => write(&state, STATE).map_err(broken)?,
        Some(there) if there == STATE => {}
        // OpenCode loads this file only once, so a new one would not take effect.
        Some(_) => {
            return Err(ProviderError(format!(
                "Cannot update OpenCode bridge state module at {}",
                state.display()
            )));
        }
    }
    let plugin = folder.join("server.js");
    if read(&plugin).map_err(broken)?.as_deref() != Some(PLUGIN) {
        write(&plugin, PLUGIN).map_err(broken)?;
    }
    Ok(())
}

/// Another daemon may have made the folder just now. Empty if the file does not come.
fn wait_for(path: &Path) -> io::Result<String> {
    let mut waited = Duration::ZERO;
    loop {
        match fs::read_to_string(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                if waited >= WAIT_LIMIT {
                    return Ok(String::new());
                }
                std::thread::sleep(WAIT_AGAIN);
                waited += WAIT_AGAIN;
            }
            found => return found,
        }
    }
}

/// The user's settings for a server that we start, with the plugin.
pub fn with_plugin(content: Option<&str>, folder: &Path) -> Result<String, ProviderError> {
    let wrong = |why: &str| ProviderError(why.into());
    let settings = match content.filter(|content| !content.trim().is_empty()) {
        Some(content) => serde_json::from_str(content)
            .map_err(|error| ProviderError(format!("{CONTENT} is not valid: {error}")))?,
        None => Value::Object(Map::new()),
    };
    let Value::Object(mut settings) = settings else {
        return Err(wrong("OPENCODE_CONFIG_CONTENT must contain a JSON object"));
    };
    let address = Url::from_file_path(folder);
    let address = address.map_err(|()| wrong("The daemon's folder has no whole path"))?;
    let mut plugins = match settings.shift_remove("plugins") {
        None => vec![],
        Some(Value::Array(plugins)) => plugins,
        Some(_) => return Err(wrong("OpenCode v2 plugins must be an array")),
    };
    plugins.retain(|plugin| *plugin != address.as_str() && plugin["package"] != address.as_str());
    plugins.push(json!({ "package": address.as_str(), "options": {} }));
    settings.insert("plugins".into(), plugins.into());
    Ok(Value::Object(settings).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn installing_changes_nothing_else_and_can_be_done_again() {
        let folder = TestFolder::new();
        let settings = folder.0.join("opencode");
        assert!(!is_installed(&settings));
        fs::create_dir(&settings).unwrap();
        fs::write(settings.join("opencode.json"), "{}").unwrap();
        install(&settings).unwrap();
        assert!(is_installed(&settings));
        let plugin = settings.join(MANAGED).join("server.js");
        fs::write(&plugin, "older").unwrap();
        install(&settings).unwrap();
        assert_eq!(fs::read(&plugin).unwrap(), PLUGIN);
        let own = fs::read_to_string(settings.join("opencode.json")).unwrap();
        assert_eq!(own, "{}");

        fs::write(settings.join(MANAGED).join("state.mjs"), "other").unwrap();
        let error = install(&settings).unwrap_err().0;
        assert!(error.starts_with("Cannot update OpenCode bridge state module"));
    }

    #[test]
    fn the_first_plugin_has_the_same_name_as_with_paseo() {
        let folder = TestFolder::new();
        unpack_first(&folder.0).unwrap();
        unpack_first(&folder.0).unwrap();
        let entries = fs::read_dir(folder.0.join("runtime/opencode")).unwrap();
        let names: Vec<_> = entries.map(|entry| entry.unwrap().file_name()).collect();
        let digest = "d02201db44bbe121a541882887352959ccca367084e10028fad4cb6dab769fc7";
        assert_eq!(names, [format!("paseo-{digest}.mjs").as_str()]);
    }

    #[test]
    fn a_folder_of_somebody_else_stays_as_it_is() {
        let folder = TestFolder::new();
        let own = folder.0.join(MANAGED);
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("package.json"), r#"{"name":"mine"}"#).unwrap();
        let error = install(&folder.0).unwrap_err().0;
        assert!(error.ends_with("is not managed by Paseo"), "{error}");
        assert_eq!(fs::read_dir(&own).unwrap().count(), 1);
    }

    #[test]
    fn the_settings_folder_can_be_named_in_three_ways() {
        let folder = |known: Vec<(&str, &str)>| {
            settings_folder(|name| {
                let found = known.iter().find(|(known, _)| *known == name)?;
                Some(found.1.into())
            })
        };
        let home = ("HOME", "/top");
        assert_eq!(folder(vec![home]), Path::new("/top/.config/opencode"));
        let settings = ("XDG_CONFIG_HOME", "/set");
        assert_eq!(folder(vec![home, settings]), Path::new("/set/opencode"));
        let own = ("OPENCODE_CONFIG_DIR", "/own");
        assert_eq!(folder(vec![home, settings, own]), Path::new("/own"));
    }

    #[test]
    fn a_servers_settings_keep_what_the_user_has() {
        let folder = Path::new("/top/plugin");
        let ours = json!({ "package": "file:///top/plugin", "options": {} });
        let read = |text: String| serde_json::from_str::<Value>(&text).unwrap();
        let first = with_plugin(None, folder).unwrap();
        assert_eq!(read(first.clone()), json!({ "plugins": [ours] }));
        assert_eq!(with_plugin(Some(&first), folder).unwrap(), first);
        let own = r#"{ "model": "a/b", "plugins": ["mine"] }"#;
        let both = read(with_plugin(Some(own), folder).unwrap());
        assert_eq!(both, json!({ "model": "a/b", "plugins": ["mine", ours] }));
        assert!(with_plugin(Some("[]"), folder).is_err());
        assert!(with_plugin(Some(r#"{"plugins":1}"#), folder).is_err());
    }
}
