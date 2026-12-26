//! What to tell a person when a connection fails, or a daemon refuses it. In Paseo's words.

use crate::javascript::trim;

const PASSWORD: &str = "Password required";
const UPDATE: &str = "Update required";

/// What there is to say when nothing is known.
pub const CANNOT_CONNECT: &str =
    "Unable to connect. Check the host/port and that the daemon is reachable.";

/// Why a daemon does not take the app in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub title: String,
    pub description: Option<&'static str>,
    /// The daemon's own words, and whose they are.
    pub from_host: Option<String>,
    /// For the end of a row.
    pub in_short: &'static str,
    /// Another password would help.
    pub wants_password: bool,
}

impl Refusal {
    /// `reason`, `accepts` and `message` are what the daemon at `host` said. A reason that the app
    /// knows is told in the app's own words only.
    pub fn new(reason: &str, accepts: &[String], message: Option<&str>, host: &str) -> Self {
        let takes_password = accepts.iter().any(|way| way == "password");
        let known = |title: &str, description, in_short, wants_password| Self {
            title: title.into(),
            in_short,
            description: Some(description),
            from_host: None,
            wants_password,
        };
        let asks = "Enter this host's password to connect.";
        match reason {
            "password_required" => return known("Password required", asks, PASSWORD, true),
            "incorrect_password" => {
                let description = "The saved password was rejected by this host.";
                return known("Incorrect password", description, PASSWORD, true);
            }
            "incompatible_protocol" => {
                let description = "This host requires a newer version of Paseo.";
                return known("Update Paseo to connect", description, UPDATE, false);
            }
            _ => {}
        }
        let from_host = message.map(|message| format!("Message from {host}: “{message}”"));
        let unless_told = |description| from_host.is_none().then_some(description);
        let (title, description, in_short) = if takes_password {
            ("Password required".into(), unless_told(asks), PASSWORD)
        } else if accepts.is_empty() {
            (
                format!("Connection refused by {host}"),
                unless_told("Check this host's settings and try again."),
                "Refused",
            )
        } else {
            let description =
                "This host requires a sign-in method this version of Paseo does not support.";
            ("Update Paseo to connect".into(), Some(description), UPDATE)
        };
        Self {
            title,
            description,
            from_host,
            in_short,
            wants_password: takes_password,
        }
    }
}

/// Tells that `uri` could not be reached. `reasons` are the technical ones.
pub fn describe_failure(uri: &str, reasons: &[&str]) -> String {
    let mut details: Vec<&str> = vec![];
    for reason in reasons.iter().map(|reason| trim(reason)) {
        if !reason.is_empty() && !details.contains(&reason) {
            details.push(reason);
        }
    }
    let says_nothing = |reason: &&str| {
        let reason = reason.to_lowercase();
        reason == "transport error" || reason == "transport closed"
    };
    let details = match details[..] {
        [] => None,
        [first, ..] if details.iter().all(says_nothing) => {
            Some(format!("{first} (no additional details provided)"))
        }
        _ => Some(details.join(" — ")),
    };
    let meaning = meaning(&details.as_deref().unwrap_or_default().to_lowercase());
    let details = details.filter(|details| details != meaning);
    let details = details.map(|details| format!("\nDetails: {details}"));
    let details = details.unwrap_or_default();
    format!("We failed to connect to {uri}.\n{meaning}{details}")
}

/// The most telling of the technical reasons, where nothing else is said. `last` is what the
/// connection itself remembers.
pub fn best_reason(reason: &str, last: Option<&str>) -> String {
    let is = |text: &str, words: &[&str]| words.contains(&text.to_lowercase().as_str());
    let (reason, last) = (trim(reason), last.map(trim).filter(|last| !last.is_empty()));
    let told = last.filter(|last| {
        let nothing = ["transport error", "transport closed", "unable to connect"];
        !is(last, &nothing)
    });
    match (reason, last) {
        ("", last) => last.unwrap_or("Unable to connect").to_owned(),
        (reason, _) if is(reason, &["transport error", "transport closed"]) => {
            told.unwrap_or(reason).to_owned()
        }
        (reason, _) => reason.to_owned(),
    }
}

fn meaning(details: &str) -> &'static str {
    const NOT_FOUND: &str = "Host not found. Check the hostname and try again.";
    let says = |words: &[&str]| words.iter().any(|word| details.contains(word));
    if says(&["timed out"]) {
        "Connection timed out. Check the host/port and your network."
    } else if says(&[
        "econnrefused",
        "connection refused",
        "err_connection_refused",
    ]) {
        "Connection refused. Is the server running at this address?"
    } else if says(&["unable to resolve host", "enotfound"]) {
        NOT_FOUND
    } else if says(&[
        "certificate",
        "certpathvalidator",
        "trust anchor",
        "tls",
        "ssl",
    ]) {
        "TLS error. Direct connections use SSL only when a TLS terminator is in front of the daemon."
    } else if says(&["not found"]) {
        NOT_FOUND
    } else if says(&["ehostunreach", "host is unreachable"]) {
        "Host is unreachable. Check your network and firewall."
    } else {
        CANNOT_CONNECT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_tells_what_it_means_and_the_details() {
        assert_eq!(
            describe_failure(
                "tcp://box:1",
                &["Transport error", " Connection refused (61) "]
            ),
            "We failed to connect to tcp://box:1.\n\
             Connection refused. Is the server running at this address?\n\
             Details: Transport error — Connection refused (61)"
        );
        assert_eq!(
            describe_failure("tcp://box:1", &["Transport error", "Transport error"]),
            "We failed to connect to tcp://box:1.\n\
             Unable to connect. Check the host/port and that the daemon is reachable.\n\
             Details: Transport error (no additional details provided)"
        );
        assert_eq!(
            describe_failure("tcp://box:1", &[]),
            "We failed to connect to tcp://box:1.\n\
             Unable to connect. Check the host/port and that the daemon is reachable."
        );
    }

    #[test]
    fn the_reason_that_says_more_is_shown() {
        assert_eq!(
            best_reason("Transport closed", Some(" refused ")),
            "refused"
        );
        assert_eq!(
            best_reason("Transport closed", Some("Transport error")),
            "Transport closed"
        );
        assert_eq!(
            best_reason("Connection timed out", Some("refused")),
            "Connection timed out"
        );
        assert_eq!(best_reason("", None), "Unable to connect");
    }

    #[test]
    fn a_refusal_shows_the_hosts_words_only_when_the_app_has_none() {
        let password = ["password".to_owned()];
        let known = Refusal::new("incorrect_password", &password, Some("Go away"), "box:1");
        assert_eq!(known.title, "Incorrect password");
        assert_eq!(known.from_host, None);
        assert!(known.wants_password);

        let other = Refusal::new("closed", &[], Some("Go away"), "box:1");
        assert_eq!(other.title, "Connection refused by box:1");
        assert_eq!(other.description, None);
        let words = other.from_host.as_deref();
        assert_eq!(words, Some("Message from box:1: “Go away”"));

        let newer = Refusal::new("closed", &["badge".to_owned()], None, "box:1");
        assert_eq!(newer.title, "Update Paseo to connect");
        assert!(!newer.wants_password);
        assert!(Refusal::new("closed", &password, None, "box:1").wants_password);
    }
}
