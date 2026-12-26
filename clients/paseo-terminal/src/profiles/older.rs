//! Profiles from before there was a place for a prompt. A daemon can still have such a one for a program that Paseo starts
//! with a prompt by now.

use super::{Profile, own, program};

/// Puts a place for a prompt at the end, if nothing in the profile could mean something else then. The daemon keeps the
/// profile as it is.
pub(super) fn with_prompt(mut profile: Profile) -> Profile {
    let program = program(&profile.command);
    let known = own().into_iter().find(|own| own.command == program);
    if let Some(known) = known
        && !profile.takes_prompt()
        && !has_word(&program, &profile.args)
    {
        profile.args.extend(known.args);
    }
    profile
}

/// Whether there is an argument that belongs to no option, such as a command of the program or a prompt.
fn has_word(program: &str, args: &[String]) -> bool {
    let with_value = options_with_value(program);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--" || !arg.starts_with('-') {
            return true;
        }
        if with_value.contains(&&**arg) {
            // The next one is its value.
            args.next();
        }
    }
    false
}

/// Those that can have their value in an argument of its own. The list is Paseo's. Any other option before a word keeps
/// the profile as it is.
fn options_with_value(program: &str) -> &'static [&'static str] {
    match program {
        "claude" => &[
            "--add-dir",
            "--agent",
            "--agents",
            "--allowed-tools",
            "--allowedTools",
            "--append-system-prompt",
            "--betas",
            "--debug-file",
            "--disallowed-tools",
            "--disallowedTools",
            "--effort",
            "--fallback-model",
            "--file",
            "--input-format",
            "--json-schema",
            "--max-budget-usd",
            "--mcp-config",
            "--model",
            "--name",
            "--output-format",
            "--permission-mode",
            "--plugin-dir",
            "--plugin-url",
            "--remote-control-session-name-prefix",
            "--settings",
            "--system-prompt",
            "--system-prompt-file",
            "--tools",
            "-n",
        ],
        "codex" => &[
            "--add-dir",
            "--ask-for-approval",
            "--cd",
            "--config",
            "--disable",
            "--enable",
            "--image",
            "--local-provider",
            "--model",
            "--profile",
            "--remote",
            "--remote-auth-token-env",
            "--sandbox",
            "-C",
            "-a",
            "-c",
            "-i",
            "-m",
            "-p",
            "-s",
        ],
        "opencode" => &[
            "--agent",
            "--cors",
            "--hostname",
            "--log-level",
            "--mdns-domain",
            "--model",
            "--port",
            "--prompt",
            "--replay-limit",
            "--session",
            "-m",
            "-s",
        ],
        "pi" => &[
            "--api-key",
            "--append-system-prompt",
            "--exclude-tools",
            "--export",
            "--extension",
            "--fork",
            "--mode",
            "--model",
            "--models",
            "--name",
            "--prompt-template",
            "--provider",
            "--session",
            "--session-dir",
            "--session-id",
            "--skill",
            "--system-prompt",
            "--theme",
            "--thinking",
            "--tools",
            "-e",
            "-n",
            "-t",
            "-xt",
        ],
        _ => &[],
    }
}

/// Paseo's own cases, and a few more.
#[cfg(test)]
mod tests {
    use paseo_protocol::TerminalProfile;

    use super::super::PROMPT;
    use super::*;

    fn args_of(command: &str, args: &[&str]) -> Vec<String> {
        let told = TerminalProfile {
            id: "profile_1".into(),
            name: "Mine".into(),
            command: command.into(),
            args: Some(args.iter().map(|arg| (*arg).into()).collect()),
            icon: None,
            extra: Default::default(),
        };
        let all = Profile::all(Some(&[told]));
        all[0].args.clone()
    }

    #[test]
    fn a_program_that_paseo_knows_gets_a_place_for_a_prompt() {
        for (command, args, last) in [
            ("claude", &[][..], PROMPT),
            ("codex", &["--yolo"], PROMPT),
            ("/usr/local/bin/codex", &[], PROMPT),
            ("codex.cmd", &["--profile", "work"], PROMPT),
            ("codex", &["--profile=work"], PROMPT),
            ("opencode", &["-m", "some/model"], "--prompt={{{prompt}}}"),
            ("pi", &["--provider", "x", "--verbose"], PROMPT),
        ] {
            let mut wanted: Vec<_> = args.iter().map(ToString::to_string).collect();
            wanted.push(last.into());
            assert_eq!(args_of(command, args), wanted, "{command} {args:?}");
        }
    }

    #[test]
    fn a_profile_that_means_something_else_stays() {
        for (command, args) in [
            ("codex", &["--profile", "work", "login"][..]),
            ("claude", &["fix it"]),
            ("claude", &["--unknown", "value"]),
            ("claude", &["--"]),
            ("claude", &["--print", PROMPT]),
            ("htop", &["--tree"]),
            ("cursor-agent", &[]),
        ] {
            assert_eq!(args_of(command, args), args, "{command} {args:?}");
        }
    }
}
