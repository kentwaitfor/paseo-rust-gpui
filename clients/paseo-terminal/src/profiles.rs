//! What a user can start in a new terminal, besides a shell.
//!
//! A profile can say where a prompt goes. Whoever starts one from a menu writes none.

mod older;

use paseo_protocol::TerminalProfile;

/// Marks the place of a prompt in a command or in one of its arguments.
const PROMPT: &str = "{{{prompt}}}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    command: String,
    args: Vec<String>,
    icon: Option<String>,
}

/// What the daemon starts for a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    /// Of the terminal.
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
}

/// Whose icon a profile has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sign {
    /// The user, or the daemon, chose this provider. There may be no such provider.
    Chosen(String),
    /// The provider with this name, if there is one.
    Guessed(String),
    /// Chosen to have none.
    None,
}

impl Profile {
    /// Those that the daemon has, or Paseo's own if the daemon does not say.
    pub fn all(told: Option<&[TerminalProfile]>) -> Vec<Self> {
        match told {
            Some(told) => told
                .iter()
                .map(Self::from)
                .map(older::with_prompt)
                .collect(),
            None => own(),
        }
    }

    /// Whether there is a place for a prompt in it.
    pub fn takes_prompt(&self) -> bool {
        let mut all = self.args.iter().chain([&self.command]);
        all.any(|part| part.contains(PROMPT))
    }

    /// Without a prompt.
    pub fn launch(&self) -> Launch {
        self.launch_with("")
    }

    /// Arguments that only carry a prompt are left out if there is none, because an empty one says
    /// something else to a program.
    pub fn launch_with(&self, prompt: &str) -> Launch {
        let args = self.args.iter();
        let args = args.filter(|arg| !prompt.is_empty() || !only_carries_prompt(arg));
        Launch {
            name: self.name.clone(),
            command: self.command.replace(PROMPT, prompt),
            args: args.map(|arg| arg.replace(PROMPT, prompt)).collect(),
        }
    }

    pub fn sign(&self) -> Sign {
        match self.icon.as_deref() {
            Some("") => Sign::None,
            Some(icon) => Sign::Chosen(icon.into()),
            None => Sign::Guessed(program(&self.command)),
        }
    }
}

impl Launch {
    /// To read, and not for a shell.
    pub fn written(&self) -> String {
        let args = self.args.iter().map(String::as_str);
        let all: Vec<_> = [&*self.command].into_iter().chain(args).collect();
        all.join(" ")
    }
}

impl From<&TerminalProfile> for Profile {
    fn from(told: &TerminalProfile) -> Self {
        Self {
            id: told.id.clone(),
            name: told.name.clone(),
            command: told.command.clone(),
            args: told.args.clone().unwrap_or_default(),
            icon: told.icon.clone(),
        }
    }
}

fn own() -> Vec<Profile> {
    let own = [
        ("claude", "Claude Code", PROMPT),
        ("codex", "Codex", PROMPT),
        // Its first argument would be a folder.
        ("opencode", "OpenCode", "--prompt={{{prompt}}}"),
        ("pi", "Pi", PROMPT),
    ];
    let own = own.map(|(id, name, arg)| Profile {
        id: id.into(),
        name: name.into(),
        command: id.into(),
        args: vec![arg.into()],
        icon: Some(id.into()),
    });
    own.into()
}

fn only_carries_prompt(arg: &str) -> bool {
    let value = match arg.split_once('=') {
        Some((option, value)) if !option.is_empty() => value,
        _ => arg,
    };
    value == PROMPT
}

/// The name of a program without its folder and what follows the first dot, in small letters.
fn program(command: &str) -> String {
    let file = command.rsplit(['/', '\\']).next().unwrap_or(command);
    let file = file.to_lowercase();
    let name = match file.split_once('.') {
        Some((name, _)) if !name.is_empty() => name,
        _ => &file,
    };
    match name {
        "cursor-agent" => "cursor".into(),
        name => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(command: &str, args: &[&str], icon: Option<&str>) -> Profile {
        Profile {
            id: "1".into(),
            name: "Mine".into(),
            command: command.into(),
            args: args.iter().map(ToString::to_string).collect(),
            icon: icon.map(Into::into),
        }
    }

    #[test]
    fn paseos_own_start_without_arguments() {
        let own = Profile::all(None);
        let started: Vec<_> = own.iter().map(Profile::launch).collect();
        let commands: Vec<_> = started.iter().map(|one| &*one.command).collect();
        assert_eq!(commands, ["claude", "codex", "opencode", "pi"]);
        assert!(started.iter().all(|one| one.args.is_empty()), "{started:?}");
        assert_eq!(Profile::all(Some(&[])), [], "the user wants none");
    }

    #[test]
    fn only_a_whole_argument_for_the_prompt_is_left_out() {
        for (args, left) in [
            (&["--yolo", PROMPT][..], &["--yolo"][..]),
            (&["--prompt={{{prompt}}}"], &[]),
            (&["={{{prompt}}}"], &["="]),
            (&["--a=b={{{prompt}}}"], &["--a=b="]),
            (&["-c", "echo {{{prompt}}}"], &["-c", "echo "]),
            (&["{{{prompt}}}/{{{prompt}}}"], &["/"]),
            (&["", "--a="], &["", "--a="]),
        ] {
            assert_eq!(profile("sh", args, None).launch().args, left, "{args:?}");
        }
        let launch = profile("{{{prompt}}}-run", &[], None).launch();
        assert_eq!((&*launch.name, &*launch.command), ("Mine", "-run"));
    }

    #[test]
    fn the_command_tells_the_icon_if_nobody_chose_one() {
        for (command, guess) in [
            ("claude", "claude"),
            ("CODEX", "codex"),
            ("/usr/local/bin/gemini", "gemini"),
            (r"C:\Program Files\Codex\codex.exe", "codex"),
            ("/usr/local/bin/cursor-agent", "cursor"),
            ("cursor-tool", "cursor-tool"),
            (".claude", ".claude"),
            ("claude.old.sh", "claude"),
            ("", ""),
        ] {
            let sign = profile(command, &[], None).sign();
            assert_eq!(sign, Sign::Guessed(guess.into()), "{command}");
        }
        let chosen = profile("cursor-agent", &[], Some("claude"));
        assert_eq!(chosen.sign(), Sign::Chosen("claude".into()));
        assert_eq!(profile("claude", &[], Some("")).sign(), Sign::None);
    }

    #[test]
    fn a_prompt_goes_to_its_place() {
        let echo = profile("sh", &["-c", "echo $0", PROMPT], None);
        assert!(echo.takes_prompt());
        let launch = echo.launch_with("two words");
        assert_eq!(launch.args, ["-c", "echo $0", "two words"]);
        assert_eq!(echo.launch().written(), "sh -c echo $0");
        assert!(profile("{{{prompt}}}", &[], None).takes_prompt());
        assert!(!profile("sh", &["-c", "ls"], None).takes_prompt());
    }
}
