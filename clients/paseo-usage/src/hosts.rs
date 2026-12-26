//! Which host the usage is of.

/// A daemon that the app knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub id: String,
    pub label: String,
    pub is_connected: bool,
    /// The app reaches for it for the first time, or it did not say yet what it can do.
    pub is_connecting: bool,
    /// Whether it can tell of usage.
    pub reports: bool,
}

/// What decides about the host.
#[derive(Debug, Clone, Copy)]
pub struct Choice<'a> {
    /// The one that the user chose.
    pub picked: Option<&'a str>,
    /// That of the workspace that is open, or was last.
    pub active: Option<&'a str>,
    pub hosts: &'a [Host],
}

impl<'a> Choice<'a> {
    /// The one in the sidebar. It is connected and tells of usage.
    pub fn in_sidebar(self) -> Option<&'a Host> {
        let mut hosts = self.reporting();
        let find = |id: Option<&str>| self.reporting().find(|host| Some(host.id.as_str()) == id);
        find(self.picked)
            .or_else(|| find(self.active))
            .or_else(|| hosts.next())
    }

    /// Whether there may be one in the sidebar soon.
    pub fn is_pending(self) -> bool {
        self.in_sidebar().is_none() && self.hosts.iter().any(|host| host.is_connecting)
    }

    /// The one in the dialog. It can be one that has to be updated first, if the user chose it.
    pub fn in_dialog(self) -> Option<&'a Host> {
        let mut connected = self.connected();
        let is_picked = |host: &&Host| Some(host.id.as_str()) == self.picked;
        let picked = self.connected().find(is_picked);
        picked
            .or_else(|| self.in_sidebar())
            .or_else(|| connected.next())
    }

    /// Those that the user can choose from.
    pub fn connected(self) -> impl Iterator<Item = &'a Host> {
        self.hosts.iter().filter(|host| host.is_connected)
    }

    fn reporting(self) -> impl Iterator<Item = &'a Host> {
        self.connected().filter(|host| host.reports)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(id: &str, is_connected: bool, reports: bool) -> Host {
        Host {
            id: id.into(),
            label: id.into(),
            is_connected,
            is_connecting: false,
            reports,
        }
    }

    fn found(host: Option<&Host>) -> Option<&str> {
        host.map(|host| host.id.as_str())
    }

    #[test]
    fn the_chosen_host_comes_first_while_it_can_tell() {
        let hosts = [
            host("a", true, true),
            host("b", true, true),
            host("old", true, false),
            host("away", false, true),
        ];
        let choice = |picked, active| Choice {
            picked,
            active,
            hosts: &hosts,
        };
        for (picked, active, sidebar, dialog) in [
            (None, None, "a", "a"),
            (None, Some("b"), "b", "b"),
            (Some("a"), Some("b"), "a", "a"),
            (Some("old"), Some("b"), "b", "old"),
            (Some("away"), None, "a", "a"),
        ] {
            let choice = choice(picked, active);
            assert_eq!(found(choice.in_sidebar()), Some(sidebar));
            assert_eq!(found(choice.in_dialog()), Some(dialog));
        }
    }

    #[test]
    fn without_one_that_can_tell_another_says_why() {
        let old = [host("old", true, false)];
        let mut choice = Choice {
            picked: None,
            active: None,
            hosts: &old,
        };
        assert_eq!(found(choice.in_sidebar()), None);
        assert_eq!(found(choice.in_dialog()), Some("old"));
        assert!(!choice.is_pending());
        let coming = [Host {
            is_connecting: true,
            ..host("new", false, false)
        }];
        choice.hosts = &coming;
        assert!(choice.is_pending());
        assert_eq!(found(choice.in_dialog()), None);
    }
}
