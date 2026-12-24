//! The options that Paseo lets a user set for Claude, and what may be in each of them.

use serde_json::{Map, Value};

use super::setup::FAST;
use super::{ID, models};
use crate::adapters::shapes::Shape::{
    self, Count, Fields, Flag, Named, Needs, Text, TextOrNull, Texts,
};
use crate::providers::ProviderError;

const NETWORK: Shape = Fields(&[
    ("allowedDomains", Texts),
    ("deniedDomains", Texts),
    ("strictAllowlist", Flag),
    ("allowManagedDomainsOnly", Flag),
    ("allowUnixSockets", Texts),
    ("allowAllUnixSockets", Flag),
    ("allowLocalBinding", Flag),
    ("allowMachLookup", Texts),
    ("httpProxyPort", Count),
    ("socksProxyPort", Count),
    (
        "tlsTerminate",
        Fields(&[("caCertPath", Text), ("caKeyPath", Text)]),
    ),
]);

const FILES: Shape = Fields(&[
    ("allowWrite", Texts),
    ("denyWrite", Texts),
    ("denyRead", Texts),
    ("allowRead", Texts),
    ("allowManagedReadPathsOnly", Flag),
    ("disabled", Flag),
]);

const OPTIONS: Shape = Fields(&[
    (FAST, Flag),
    (models::ULTRACODE, Flag),
    ("allowedTools", Texts),
    ("disallowedTools", Texts),
    ("additionalDirectories", Texts),
    ("extraArgs", Named(&TextOrNull)),
    (
        "sandbox",
        Fields(&[
            ("enabled", Flag),
            ("failIfUnavailable", Flag),
            ("autoAllowBashIfSandboxed", Flag),
            ("excludedCommands", Texts),
            ("allowUnsandboxedCommands", Flag),
            ("network", NETWORK),
            ("filesystem", FILES),
            ("ignoreViolations", Named(&Texts)),
            ("enableWeakerNestedSandbox", Flag),
            (
                "ripgrep",
                Needs("command", &[("command", Text), ("args", Texts)]),
            ),
        ]),
    ),
    (
        "settings",
        Fields(&[
            (
                "permissions",
                Fields(&[("allow", Texts), ("ask", Texts), ("deny", Texts)]),
            ),
            (
                "sandbox",
                Fields(&[
                    ("enabled", Flag),
                    ("failIfUnavailable", Flag),
                    ("autoAllowBashIfSandboxed", Flag),
                    ("excludedCommands", Texts),
                    ("allowUnsandboxedCommands", Flag),
                    ("network", NETWORK),
                    ("filesystem", FILES),
                ]),
            ),
        ]),
    ),
]);

/// Refuses options that Claude does not have, or not with such a value, in Paseo's words.
pub fn check(options: &Map<String, Value>) -> Result<(), ProviderError> {
    OPTIONS.check_all(ID, options)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn issues(options: Value) -> String {
        let checked = check(options.as_object().unwrap());
        let error = checked.err().map(|error| error.0).unwrap_or_default();
        error.replace("Invalid providerOptions for 'claude': ", "")
    }

    #[test]
    fn options_that_claude_has_are_fine() {
        let options = json!({
            "fast_mode": true,
            "extraArgs": { "verbose": null, "name": "x" },
            "sandbox": {
                "network": { "httpProxyPort": 8080 },
                "ripgrep": { "command": "rg" },
                "ignoreViolations": { "a": ["b"] },
            },
            "settings": { "permissions": { "allow": ["Bash"] } },
        });
        assert_eq!(issues(options), "");
    }

    /// The expected texts are what Paseo's own check says.
    #[test]
    fn others_are_refused_in_paseos_words() {
        let cases = [
            (
                json!({ "allowedTools": "a", "fast_mode": 1 }),
                "providerOptions.fast_mode: Invalid input: expected boolean, received number; \
                 providerOptions.allowedTools: Invalid input: expected array, received string",
            ),
            (
                json!({ "extraArgs": { "a": null, "b": 3 } }),
                "providerOptions.extraArgs.b: Invalid input: expected string, received number",
            ),
            (
                json!({ "sandbox": {
                    "network": { "httpProxyPort": 0, "socksProxyPort": 1.5 },
                    "ripgrep": { "args": [1] },
                    "ignoreViolations": { "a": ["b", 2], "b": 3 },
                } }),
                "providerOptions.sandbox.network.httpProxyPort: Too small: expected number to be \
                 >0; providerOptions.sandbox.network.socksProxyPort: Invalid input: expected int, \
                 received number; providerOptions.sandbox.ignoreViolations.a[1]: Invalid input: \
                 expected string, received number; providerOptions.sandbox.ignoreViolations.b: \
                 Invalid input: expected array, received number; \
                 providerOptions.sandbox.ripgrep.command: Invalid input: expected string, \
                 received undefined; providerOptions.sandbox.ripgrep.args[0]: Invalid input: \
                 expected string, received number",
            ),
            (
                json!({ "settings": { "sandbox": { "ripgrep": {} } } }),
                r#"providerOptions.settings.sandbox: Unrecognized key: "ripgrep""#,
            ),
        ];
        for (options, expected) in cases {
            assert_eq!(issues(options), expected);
        }
    }
}
