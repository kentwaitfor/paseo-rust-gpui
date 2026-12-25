//! What a user can start in a new terminal, besides a shell, as the settings show it.

/// A program with a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    /// The provider whose icon it has. Without one, the command tells it.
    pub icon: Option<String>,
}

impl Profile {
    /// What is started, in one line.
    pub fn line(&self) -> String {
        let parts = [&self.command].into_iter().chain(&self.args);
        parts.map(String::as_str).collect::<Vec<_>>().join(" ")
    }

    /// The provider whose icon it has, if there is one by this name.
    pub fn provider(&self) -> String {
        self.icon.clone().unwrap_or_else(|| {
            let program = program(&self.command).to_lowercase();
            // The only one that is not named after its provider.
            if program == "cursor-agent" {
                "cursor".into()
            } else {
                program
            }
        })
    }
}

/// Without its folder and what comes after a dot.
fn program(command: &str) -> &str {
    let name = command.rsplit(['/', '\\']).next().unwrap_or(command);
    match name.find('.') {
        None | Some(0) => name,
        Some(dot) => &name[..dot],
    }
}

/// A profile as a person types it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub command: String,
    /// With spaces between them. There is no way to write one with a space in it, as in Paseo.
    pub args: String,
}

impl From<&Profile> for Draft {
    fn from(profile: &Profile) -> Self {
        Self {
            name: profile.name.clone(),
            command: profile.command.clone(),
            args: profile.args.join(" "),
        }
    }
}

impl Draft {
    pub fn lacks_name(&self) -> bool {
        self.name.trim().is_empty()
    }

    pub fn lacks_command(&self) -> bool {
        self.command.trim().is_empty()
    }

    fn write_to(self, profile: &mut Profile) {
        self.name.trim().clone_into(&mut profile.name);
        self.command.trim().clone_into(&mut profile.command);
        profile.args = self.args.split_whitespace().map(Into::into).collect();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

/// What a person does to the list. A profile goes by its ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileChange {
    Add(Draft),
    Edit(String, Draft),
    Remove(String),
    Move(String, Direction),
}

impl ProfileChange {
    /// False if there is nothing to do, because the profile is gone or can't go any further.
    pub fn apply(self, profiles: &mut Vec<Profile>, new_id: impl FnOnce() -> String) -> bool {
        let place = |id: &str| profiles.iter().position(|profile| profile.id == id);
        match self {
            Self::Add(draft) => {
                let mut profile = Profile {
                    id: new_id(),
                    name: String::new(),
                    command: String::new(),
                    args: vec![],
                    icon: None,
                };
                draft.write_to(&mut profile);
                profiles.push(profile);
            }
            Self::Edit(id, draft) => {
                let Some(at) = place(&id) else { return false };
                draft.write_to(&mut profiles[at]);
            }
            Self::Remove(id) => {
                let Some(at) = place(&id) else { return false };
                profiles.remove(at);
            }
            Self::Move(id, direction) => {
                let Some(at) = place(&id) else { return false };
                let to = match direction {
                    Direction::Up => at.checked_sub(1),
                    Direction::Down => Some(at + 1).filter(|to| *to < profiles.len()),
                };
                let Some(to) = to else { return false };
                profiles.swap(at, to);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str, command: &str, args: &str) -> Draft {
        Draft {
            name: name.into(),
            command: command.into(),
            args: args.into(),
        }
    }

    fn changed(profiles: &mut Vec<Profile>, change: ProfileChange) -> bool {
        let id = format!("new-{}", profiles.len());
        change.apply(profiles, || id)
    }

    #[test]
    fn a_draft_is_written_without_needless_spaces() {
        let mut profiles = vec![];
        let add = ProfileChange::Add(draft(" Mine ", " vim ", "  -n   notes.md "));
        assert!(changed(&mut profiles, add));
        let mine = &profiles[0];
        assert_eq!((&*mine.id, &*mine.name), ("new-0", "Mine"));
        assert_eq!(mine.line(), "vim -n notes.md");
        assert_eq!(Draft::from(mine), draft("Mine", "vim", "-n notes.md"));
        let edit = ProfileChange::Edit("new-0".into(), draft("Mine", "vim", " "));
        assert!(changed(&mut profiles, edit));
        assert_eq!(profiles[0].line(), "vim");
    }

    #[test]
    fn a_profile_moves_by_one_place_and_not_over_the_end() {
        let mut profiles = vec![];
        for name in ["a", "b", "c"] {
            changed(&mut profiles, ProfileChange::Add(draft(name, name, "")));
        }
        let go = |id: &str, direction| ProfileChange::Move(id.into(), direction);
        assert!(!changed(&mut profiles, go("new-0", Direction::Up)));
        assert!(!changed(&mut profiles, go("new-2", Direction::Down)));
        assert!(changed(&mut profiles, go("new-0", Direction::Down)));
        assert!(changed(&mut profiles, go("new-2", Direction::Up)));
        let order = profiles.iter().map(|profile| &*profile.name);
        assert_eq!(order.collect::<Vec<_>>(), ["b", "c", "a"]);
        assert!(changed(
            &mut profiles,
            ProfileChange::Remove("new-2".into())
        ));
        assert!(!changed(
            &mut profiles,
            ProfileChange::Remove("new-2".into())
        ));
        assert_eq!(profiles.len(), 2);
    }

    #[test]
    fn the_command_tells_the_provider_unless_one_is_chosen() {
        let provider = |command: &str, icon: Option<&str>| {
            let profile = Profile {
                id: String::new(),
                name: String::new(),
                command: command.into(),
                args: vec![],
                icon: icon.map(Into::into),
            };
            profile.provider()
        };
        assert_eq!(provider("/usr/local/bin/Codex", None), "codex");
        assert_eq!(provider(r"C:\tools\codex.cmd", None), "codex");
        assert_eq!(provider(".hidden", None), ".hidden");
        assert_eq!(provider("codex", Some("pi")), "pi");
        assert_eq!(provider("cursor-agent", None), "cursor");
    }
}
