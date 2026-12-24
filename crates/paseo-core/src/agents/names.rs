//! Finds the agent that somebody means by an id, the start of one, or a title.

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoAgent {
    #[error("Agent identifier cannot be empty")]
    Empty,
    #[error("Agent not found: {0}")]
    Unknown(String),
    /// `by` is what the text could be, and `ids` starts the first few that fit.
    #[error("Agent {by} \"{text}\" is ambiguous ({ids})")]
    Ambiguous {
        by: &'static str,
        text: String,
        ids: String,
    },
}

/// Whether this is a complete id, as Paseo makes them.
pub fn is_full_id(text: &str) -> bool {
    let mut parts = text.split('-');
    let lengths = [8, 4, 4, 4, 12];
    let fits = |length: usize| {
        let part = parts.next().unwrap_or_default();
        part.len() == length && part.bytes().all(|byte| byte.is_ascii_hexdigit())
    };
    lengths.map(fits) == [true; 5] && parts.next().is_none()
}

/// The id of the one agent that `text` means. Each agent comes with its id and title.
///
/// A complete id never means another agent by its title, so that nothing happens to the wrong one.
pub fn named(text: &str, agents: &[(String, Option<String>)]) -> Result<String, NoAgent> {
    let text = text.trim();
    if text.is_empty() {
        return Err(NoAgent::Empty);
    }
    let mut ids = agents.iter().map(|(id, _)| id);
    if ids.any(|id| id == text) {
        return Ok(text.into());
    }
    let unknown = || NoAgent::Unknown(text.into());
    if is_full_id(text) {
        return Err(unknown());
    }
    let started = agents.iter().filter(|(id, _)| id.starts_with(text));
    let titled = agents
        .iter()
        .filter(|(_, title)| title.as_deref() == Some(text));
    let by_id = only("identifier", text, started.map(|(id, _)| &**id).collect())?;
    let by_title = || only("title", text, titled.map(|(id, _)| &**id).collect());
    match by_id {
        Some(id) => Ok(id),
        None => by_title()?.ok_or_else(unknown),
    }
}

fn only(by: &'static str, text: &str, found: Vec<&str>) -> Result<Option<String>, NoAgent> {
    if let [] | [_] = *found {
        return Ok(found.first().map(|id| (*id).into()));
    }
    let mut ids: Vec<String> = found
        .iter()
        .take(5)
        .map(|id| id.chars().take(8).collect())
        .collect();
    if found.len() > 5 {
        ids.push("…".into());
    }
    Err(NoAgent::Ambiguous {
        by,
        text: text.into(),
        ids: ids.join(", "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "11111111-aaaa-4000-8000-000000000001";
    const B: &str = "11111111-bbbb-4000-8000-000000000002";
    const NOBODY: &str = "11111111-cccc-4000-8000-000000000003";

    fn find(text: &str) -> Result<String, String> {
        let agents = [
            (A.into(), Some("Docs".into())),
            (B.into(), Some("Tests".into())),
            ("other-1".into(), Some("Tests".into())),
            ("other-2".into(), Some(NOBODY.into())),
        ];
        named(text, &agents).map_err(|error| error.to_string())
    }

    #[test]
    fn an_agent_is_found_by_its_id_the_start_of_it_or_its_title() {
        for (text, want) in [
            (A, A),
            (" 11111111-b ", B),
            ("Docs", A),
            ("other-1", "other-1"),
        ] {
            assert_eq!(find(text).as_deref(), Ok(want), "{text}");
        }
        let several = r#"Agent identifier "1111" is ambiguous (11111111, 11111111)"#;
        assert_eq!(find("1111").unwrap_err(), several);
        let several = r#"Agent title "Tests" is ambiguous (11111111, other-1)"#;
        assert_eq!(find("Tests").unwrap_err(), several);
        assert_eq!(find(" ").unwrap_err(), "Agent identifier cannot be empty");
        assert_eq!(find("docs").unwrap_err(), "Agent not found: docs");
    }

    #[test]
    fn a_complete_id_never_means_a_title() {
        assert_eq!(
            find(NOBODY).unwrap_err(),
            format!("Agent not found: {NOBODY}")
        );
        assert!(!is_full_id("11111111-cccc-4000-8000-000000000003-1"));
        assert!(!is_full_id("11111111-cccc-4000-8000-00000000000g"));
    }

    #[test]
    fn a_long_list_of_agents_is_cut() {
        let agents: Vec<_> = (0..6).map(|n| (format!("x{n}"), None)).collect();
        let error = named("x", &agents).unwrap_err().to_string();
        assert!(error.ends_with("(x0, x1, x2, x3, x4, …)"), "{error}");
    }
}
