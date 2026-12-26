//! How an agent begins that another agent asks for: in which mode, and whether it asks somebody.

use serde_json::{Map, Value};

use super::Mode;
use super::caller::InMode;

/// Why a new agent has no mode to begin in, in the words that the agent reads.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoMode {
    #[error("Invalid mode '{mode}' for provider '{provider}'. Available modes: {known}")]
    Unknown {
        mode: String,
        provider: String,
        known: String,
    },
    #[error(
        "cannot inherit mode '{mode}' from caller (provider '{from}') for new agent (provider \
         '{provider}'). Pass an explicit mode in settings.modeId. Available modes for \
         '{provider}': {known}"
    )]
    NotInherited {
        mode: String,
        from: String,
        provider: String,
        known: String,
    },
}

/// What is known about an agent before it begins.
#[derive(Debug, Clone, Copy)]
pub struct Beginner<'a> {
    pub provider: &'a str,
    /// The mode that was asked for.
    pub mode: Option<&'a str>,
    /// Those that its provider has.
    pub modes: &'a [Mode],
    /// The option with which its provider asks nobody, if that is not up to the mode.
    pub silencer: Option<&'a str>,
    /// The agent that asks for it, with the mode that it is in.
    pub caller: Option<InMode<'a>>,
    /// Nobody asks for it, such as when a schedule starts it. So nobody watches it either.
    pub unattended: bool,
}

impl Beginner<'_> {
    /// The mode that it begins in. `None` leaves it to the provider. Nobody watches the agents of
    /// one that asks nobody, so these ask nobody either, unless they were told to.
    pub fn begin(&self, options: &mut Map<String, Value>) -> Result<Option<String>, NoMode> {
        let by_unwatched = self.caller.is_some_and(|caller| caller.is_unattended());
        let unwatched = self.unattended || by_unwatched;
        if let (true, Some(silencer)) = (unwatched, self.silencer) {
            let entry = options.entry(silencer);
            entry.or_insert(true.into());
        }
        if let Some(mode) = self.mode {
            if self.modes.iter().any(|known| known.id == mode) {
                return Ok(Some(mode.into()));
            }
            return Err(NoMode::Unknown {
                mode: mode.into(),
                provider: self.provider.into(),
                known: self.known(),
            });
        }
        let silent = || self.modes.iter().find(|mode| mode.is_unattended());
        let Some(caller) = self.caller else {
            let silent = silent().filter(|_| self.unattended);
            return Ok(silent.map(|mode| mode.id.clone()));
        };
        if caller.provider == self.provider {
            return Ok(caller.mode.map(str::to_owned));
        }
        if unwatched {
            if self.silencer.is_some() {
                return Ok(None);
            }
            if let Some(mode) = silent() {
                return Ok(Some(mode.id.clone()));
            }
        }
        if self.modes.is_empty() {
            return Ok(None);
        }
        Err(NoMode::NotInherited {
            mode: caller.mode.unwrap_or("<none>").into(),
            from: caller.provider.into(),
            provider: self.provider.into(),
            known: self.known(),
        })
    }

    fn known(&self) -> String {
        if self.modes.is_empty() {
            return "(none)".into();
        }
        let modes: Vec<_> = self.modes.iter().map(|mode| &*mode.id).collect();
        modes.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn modes(all: &[(&str, bool)]) -> Vec<Mode> {
        let mode = |&(id, unattended): &(&str, bool)| Mode {
            id: id.into(),
            label: id.into(),
            description: None,
            icon: None,
            color_tier: None,
            permission_tier: None,
            unattended: unattended.then_some(true),
        };
        all.iter().map(mode).collect()
    }

    #[test]
    fn a_new_agent_begins_like_the_one_that_asks_for_it() {
        let own = modes(&[("ask", false), ("all", true)]);
        let other = modes(&[("plan", false), ("free", true)]);
        let watched = modes(&[("plan", false)]);
        let begin = |provider, mode, modes: &[Mode], from: Option<(&str, Option<&str>)>| {
            let caller = from.map(|(provider, mode)| InMode {
                provider,
                mode,
                modes: &own,
                asks_nobody: false,
            });
            let beginner = Beginner {
                provider,
                mode,
                modes,
                silencer: None,
                caller,
                unattended: false,
            };
            let mut options = Map::new();
            let begun = beginner.begin(&mut options);
            assert_eq!(options, Map::new());
            begun.map_err(|error| error.to_string())
        };
        let some = |mode: &str| Ok(Some(mode.to_owned()));
        let (asking, free) = (Some(("p", Some("ask"))), Some(("p", Some("all"))));

        assert_eq!(begin("p", None, &own, None), Ok(None));
        assert_eq!(begin("p", None, &own, asking), some("ask"));
        assert_eq!(begin("p", None, &own, Some(("p", None))), Ok(None));
        assert_eq!(begin("q", Some("plan"), &other, asking), some("plan"));
        // How much the caller may do itself makes no difference.
        assert_eq!(begin("q", Some("free"), &other, asking), some("free"));
        assert_eq!(begin("q", None, &other, free), some("free"));
        assert_eq!(begin("q", None, &[], asking), Ok(None));
        assert_eq!(
            begin("q", Some("x"), &other, asking).unwrap_err(),
            "Invalid mode 'x' for provider 'q'. Available modes: plan, free"
        );
        assert_eq!(
            begin("q", Some("x"), &[], None).unwrap_err(),
            "Invalid mode 'x' for provider 'q'. Available modes: (none)"
        );
        for (from, mode, modes, known) in [
            (asking, "ask", &other, "plan, free"),
            (Some(("p", None)), "<none>", &other, "plan, free"),
            (free, "all", &watched, "plan"),
        ] {
            assert_eq!(
                begin("q", None, modes, from).unwrap_err(),
                format!(
                    "cannot inherit mode '{mode}' from caller (provider 'p') for new agent \
                     (provider 'q'). Pass an explicit mode in settings.modeId. Available modes \
                     for 'q': {known}"
                )
            );
        }
    }

    #[test]
    fn only_agents_of_one_that_asks_nobody_accept_everything() {
        let offered = modes(&[("plan", false), ("free", true)]);
        let begin = |provider, mode, options: Value, asks_nobody: Option<bool>| {
            let caller = asks_nobody.map(|asks_nobody| InMode {
                provider: "p",
                mode: Some("plan"),
                modes: &offered,
                asks_nobody,
            });
            let beginner = Beginner {
                provider,
                mode,
                modes: &offered,
                silencer: Some("auto_accept"),
                caller,
                unattended: false,
            };
            let mut options = options.as_object().unwrap().clone();
            let mode = beginner.begin(&mut options).ok();
            (mode.map(Option::unwrap_or_default), Value::from(options))
        };
        let on = json!({ "auto_accept": true });
        let found = |mode: &str, options: &Value| (Some(mode.to_owned()), options.clone());

        assert_eq!(begin("q", None, json!({}), Some(true)), found("", &on));
        assert_eq!(begin("p", None, json!({}), Some(true)), found("plan", &on));
        let chosen = begin("q", Some("plan"), json!({ "a": 1 }), Some(true));
        assert_eq!(
            chosen,
            found("plan", &json!({ "a": 1, "auto_accept": true }))
        );
        let off = json!({ "auto_accept": false });
        assert_eq!(begin("q", None, off.clone(), Some(true)), found("", &off));
        // The user watches these.
        assert_eq!(
            begin("p", None, json!({}), Some(false)),
            found("plan", &json!({}))
        );
        assert_eq!(begin("q", None, json!({}), Some(false)), (None, json!({})));
        assert_eq!(begin("q", None, json!({}), None), found("", &json!({})));
    }

    #[test]
    fn an_agent_that_nobody_watches_asks_nobody() {
        let offered = modes(&[("ask", false), ("free", true)]);
        let watched = modes(&[("ask", false)]);
        let begin = |mode, modes: &[Mode], silencer| {
            let beginner = Beginner {
                provider: "p",
                mode,
                modes,
                silencer,
                caller: None,
                unattended: true,
            };
            let mut options = Map::new();
            let mode = beginner.begin(&mut options);
            (mode, Value::from(options))
        };
        let on = json!({ "auto_accept": true });
        assert_eq!(
            begin(None, &offered, None),
            (Ok(Some("free".into())), json!({}))
        );
        assert_eq!(begin(None, &watched, None), (Ok(None), json!({})));
        let chosen = begin(Some("ask"), &offered, None);
        assert_eq!(chosen, (Ok(Some("ask".into())), json!({})));
        let silenced = begin(Some("ask"), &watched, Some("auto_accept"));
        assert_eq!(silenced, (Ok(Some("ask".into())), on.clone()));
        assert_eq!(begin(None, &watched, Some("auto_accept")), (Ok(None), on));
        let error = begin(Some("lost"), &watched, None).0.unwrap_err();
        assert_eq!(
            error.to_string(),
            "Invalid mode 'lost' for provider 'p'. Available modes: ask"
        );
    }
}
