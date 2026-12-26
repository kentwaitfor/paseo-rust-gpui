//! What may not be in a report.

use std::sync::LazyLock;

use regex::{Captures, Regex};

const REMOVED: &str = "[redacted]";

/// The passwords and addresses that the app keeps. They never show in its debug text.
#[derive(Clone, Default)]
pub struct Secrets(Vec<String>);

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secrets({} hidden)", self.0.len())
    }
}

impl FromIterator<String> for Secrets {
    fn from_iter<T: IntoIterator<Item = String>>(secrets: T) -> Self {
        let mut own = Self::default();
        for secret in secrets {
            // JavaScript also trims this mark at the start of a file.
            let is_blank = |c: char| c.is_whitespace() || c == '\u{feff}';
            if !secret.chars().all(is_blank) && !own.0.contains(&secret) {
                own.0.push(secret);
            }
        }
        own
    }
}

/// What looks like a secret, wherever it came from. Each has what stays of it before the mark.
struct Looks {
    link: Regex,
    route: Regex,
    grant: Regex,
    parameter: Regex,
    field: Regex,
}

static LOOKS: LazyLock<Looks> = LazyLock::new(|| {
    // JavaScript's `\s` has this one more, and its `\b` knows only ASCII.
    let regex = |text: &str| {
        let text = text.replace("SPACE", r"\s\x{feff}");
        Regex::new(&text).expect("it is tested")
    };
    Looks {
        // The links of this app have a scheme of their own.
        link: regex(r"(?i-u:(?:paseo|sanpo))://[^SPACE]+"),
        route: regex(r"(?-u:\b)rt-[a-z2-7]{52}(?-u:\b)"),
        grant: regex(r#"(?-u:\b)(?i-u:preimage|grant)\.(?i-u:v)1\.[^SPACE"']+"#),
        parameter: regex(
            r#"([?&](?i-u:password|token|secret|key|publicKey|daemonPublicKeyB64|route|routeId|routeSecret)=)[^&SPACE"']+"#,
        ),
        field: regex(
            r#"(["']?(?i-u:password|token|secret|authorization|api[_-]?key|daemonPublicKeyB64|relayKey|routeId|routeSecret|secretB64Url)["']?[SPACE]*[:=][SPACE]*)(?:"[^"]+"|'[^']+'|[^SPACE,}]+)"#,
        ),
    }
});

impl Secrets {
    pub(crate) fn remove_from(&self, report: &str) -> String {
        let looks = &*LOOKS;
        let text = looks.link.replace_all(report, "paseo://[redacted]");
        let text = looks.route.replace_all(&text, "rt-[redacted]");
        let mut text = looks.grant.replace_all(&text, REMOVED).into_owned();
        for secret in &self.0 {
            text = text.replace(secret, REMOVED);
        }
        let keep_name = |found: &Captures| format!("{}{REMOVED}", &found[1]);
        let text = looks.parameter.replace_all(&text, keep_name);
        looks.field.replace_all(&text, keep_name).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use paseo_content::own::SCHEME;

    use super::*;

    #[test]
    fn links_of_this_app_go_too() {
        let loud = SCHEME.to_uppercase();
        let report = format!("opened {SCHEME}://pair#offer=made-up, then {loud}://x");
        let shown = Secrets::default().remove_from(&report);
        assert_eq!(shown, "opened paseo://[redacted] then paseo://[redacted]");
    }
}
