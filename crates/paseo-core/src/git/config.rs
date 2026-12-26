use std::collections::{BTreeSet, HashMap};

/// Git's settings for a folder, from `git config --list -z`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config(HashMap<String, String>);

impl Config {
    pub fn read(printed: &str) -> Self {
        let entries = printed.split('\0').filter(|entry| !entry.is_empty());
        // The last value counts, as for Git.
        let entries = entries.map(|entry| entry.split_once('\n').unwrap_or((entry, "")));
        Self(
            entries
                .map(|(key, value)| (canonical(key), value.trim().to_owned()))
                .collect(),
        )
    }

    /// `None` for a setting that is empty, too.
    pub fn get(&self, key: &str) -> Option<&str> {
        let value = self.0.get(&canonical(key)).map(String::as_str);
        value.filter(|value| !value.is_empty())
    }

    /// A setting of one branch, such as its `remote`.
    pub fn of_branch(&self, branch: &str, setting: &str) -> Option<&str> {
        self.get(&format!("branch.{branch}.{setting}"))
    }

    /// A setting of one remote, such as its `url`.
    pub fn of_remote(&self, remote: &str, setting: &str) -> Option<&str> {
        self.get(&format!("remote.{remote}.{setting}"))
    }

    /// The names of all remotes.
    pub fn remotes(&self) -> Vec<&str> {
        let names = self.0.keys().filter_map(|key| {
            let (name, _) = key.strip_prefix("remote.")?.rsplit_once('.')?;
            (!name.is_empty()).then_some(name)
        });
        let names: BTreeSet<&str> = names.collect();
        names.into_iter().collect()
    }
}

/// Upper and lower case only differ in the middle part, which is a name that the user chose.
fn canonical(key: &str) -> String {
    match (key.find('.'), key.rfind('.')) {
        (Some(first), Some(last)) if first < last => {
            let (section, name, variable) = (&key[..first], &key[first..=last], &key[last + 1..]);
            format!(
                "{}{name}{}",
                section.to_lowercase(),
                variable.to_lowercase()
            )
        }
        _ => key.to_lowercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_settings_as_git_does() {
        let config = Config::read(
            "remote.Up.url\nfirst\0remote.Up.url\n second \0core.bare\0branch.a.b.remote\nUp\0push.default\n\0",
        );
        assert_eq!(config.of_remote("Up", "URL"), Some("second"));
        assert_eq!(config.of_remote("up", "url"), None);
        assert_eq!(config.of_branch("a.b", "remote"), Some("Up"));
        assert_eq!(config.get("Core.Bare"), None);
        assert_eq!(config.get("push.default"), None);
    }
    #[test]
    fn finds_every_remote_once() {
        let config = Config::read(
            "Remote.up.url\na\0remote.up.fetch\nb\0remote.a.b.url\nc\0remote.pushdefault\nup\0remote.Up.url\0branch.x.remote\nup\0",
        );
        assert_eq!(config.remotes(), ["Up", "a.b", "up"]);
    }
}
