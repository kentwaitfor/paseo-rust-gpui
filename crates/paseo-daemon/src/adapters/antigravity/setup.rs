//! What the daemon knows about Antigravity's program before it talks to it.

use std::path::PathBuf;

use paseo_core::agents::Mode;
use serde_json::Value;

use super::PROGRAM;
use crate::adapters::installed::{self, Failure};
use crate::adapters::program::Launch;
use crate::providers::ProviderError;

/// Older ones keep models from programs that use this protocol.
const OLDEST: [u64; 3] = [1, 5, 1];
/// The first one that repeats a whole conversation before it says that it is open.
const REPEATS_FIRST: [u64; 3] = [1, 5, 15];

/// The program to start. `None` if it is not installed. `is_usual` if the user chose no other.
pub fn find(launch: &Launch, is_usual: bool) -> Option<Launch> {
    if launch.find().is_some() {
        return Some(launch.clone());
    }
    if !is_usual || launch.environment.contains_key("PATH") {
        return None;
    }
    // Its installer puts it here, which is not always in `PATH`.
    let own = launch.variable("XDG_BIN_HOME").map(PathBuf::from);
    let home = launch.variable("HOME").map(PathBuf::from);
    let folders = [own, home.map(|home| home.join(".local/bin"))];
    folders.into_iter().flatten().find_map(|folder| {
        let program = folder.join(PROGRAM[0]).to_str()?.to_owned();
        let command = [vec![program], launch.arguments.clone()].concat();
        let found = Launch::new("", Some(command), launch.environment.clone());
        found.find().map(|_| found)
    })
}

/// What the program says about its version. `None` if it says nothing.
pub async fn said(launch: &Launch) -> Result<Option<String>, Failure> {
    let mut launch = launch.clone();
    // The version comes from the program itself, not from the part that speaks the protocol.
    if let Some(at) = launch.arguments.iter().position(|word| word == PROGRAM[1]) {
        launch.arguments.truncate(at);
    }
    let printed = installed::ask(&launch, &["--version"]).await?;
    let text = printed.stdout.trim();
    let line = text.lines().next().unwrap_or_default().trim();
    let said = version(text).map_or(line, |(_, said)| said);
    Ok(Some(said.to_owned()).filter(|said| !said.is_empty()))
}

/// Which sign-in the program uses, which is another one in a session over SSH.
pub fn sign_in(launch: &Launch) -> [String; 2] {
    let is_set = |name: &&str| launch.variable(name).is_some_and(|value| !value.is_empty());
    match ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
        .iter()
        .find(|name| is_set(name))
    {
        Some(name) => [
            format!("SSH session: yes ({name})"),
            "Sign-in: can differ from agy outside SSH".into(),
        ],
        None => [
            "SSH session: no".into(),
            "Sign-in: can differ from agy over SSH".into(),
        ],
    }
}

/// Refuses a program that is too old, or that does not say which one it is.
pub async fn check_version(launch: &Launch) -> Result<(), ProviderError> {
    let oldest = written(OLDEST);
    let silent = || {
        ProviderError(format!(
            "Antigravity CLI did not report its version. Install Antigravity {oldest} or later."
        ))
    };
    let said = said(launch).await.ok().flatten().ok_or_else(silent)?;
    match version(&said) {
        Some((version, said)) if version < OLDEST => Err(ProviderError(format!(
            "Antigravity CLI {said} is older than {oldest}. Update Antigravity CLI to {oldest} or \
             later (earlier versions restrict model access for ACP clients)."
        ))),
        _ => Ok(()),
    }
}

/// The first version in a text, and how it is written there.
fn version(text: &str) -> Option<([u64; 3], &str)> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let begins = |at: usize| {
        let (before, rest) = text.split_at(at);
        rest.starts_with(|c: char| c.is_ascii_digit()) && !before.ends_with(is_part)
    };
    let begins = text.char_indices().filter(|(at, _)| begins(*at));
    begins.into_iter().find_map(|(at, _)| {
        let word = text[at..].split_whitespace().next()?;
        let mut parts = word.splitn(3, '.');
        let mut whole = || parts.next()?.parse().ok();
        let (first, second) = (whole()?, whole()?);
        let last = parts.next()?;
        let end = last.find(|c: char| !c.is_ascii_digit());
        let third = last[..end.unwrap_or(last.len())].parse().ok()?;
        Some(([first, second, third], word))
    })
}

fn written(version: [u64; 3]) -> String {
    version.map(|part| part.to_string()).join(".")
}

/// Whether the program repeats an earlier conversation before it says that it is open. `about` is
/// how it introduced itself.
pub fn repeats_first(about: &Value) -> bool {
    let version = about["version"].as_str().and_then(version);
    about["name"] == "Antigravity ACP Server"
        && version.is_some_and(|(version, _)| version >= REPEATS_FIRST)
}

/// The daemon's own mode over [`ASKS`]: it allows every tool without asking the user.
pub const FULL_ACCESS: &str = "full-access";
/// The program's mode that asks before most tools.
pub const ASKS: &str = "default";

fn full_access() -> Mode {
    Mode {
        id: FULL_ACCESS.into(),
        label: "Full access".into(),
        description: Some("Approve tool requests without asking.".into()),
        icon: Some("ShieldOff".into()),
        color_tier: Some("dangerous".into()),
        permission_tier: Some("dangerous".into()),
        unattended: Some(true),
    }
}

/// Adds to the program's modes what it does not say about them, and the daemon's own mode.
pub fn decorated(mut modes: Vec<Mode>) -> Vec<Mode> {
    for mode in &mut modes {
        let (icon, tier) = match &*mode.id {
            "default" => ("Shield", "safe"),
            "plan" => ("ShieldEllipsis", "safe"),
            "accept-edits" => ("ShieldPlus", "moderate"),
            "auto" => ("ShieldAlert", "dangerous"),
            _ => continue,
        };
        mode.icon = Some(icon.into());
        mode.permission_tier = Some(tier.into());
        // It writes outside of the folder without asking, and still asks about other things.
        if mode.id == "auto" {
            mode.unattended = Some(false);
        }
    }
    modes.push(full_access());
    modes
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_version_is_found_in_what_the_program_prints() {
        assert_eq!(version("1.5.25"), Some(([1, 5, 25], "1.5.25")));
        assert_eq!(
            version("agy (1.5.0-beta.1) x"),
            Some(([1, 5, 0], "1.5.0-beta.1)"))
        );
        // Paseo does not see a version here either.
        assert_eq!(version("agy v1.5.0"), None);
        assert_eq!(version("agy 1.5"), None);
        assert_eq!(version("unknown"), None);
    }

    #[test]
    fn only_newer_ones_repeat_a_conversation_first() {
        let about = |name: &str, version: &str| {
            let about = json!({ "name": name, "version": version });
            repeats_first(&about)
        };
        assert!(about("Antigravity ACP Server", "1.5.15"));
        assert!(about("Antigravity ACP Server", "2.0.0-beta.1"));
        assert!(!about("Antigravity ACP Server", "1.5.14"));
        assert!(!about("Other", "1.5.15"));
        assert!(!repeats_first(&Value::Null));
    }
}
