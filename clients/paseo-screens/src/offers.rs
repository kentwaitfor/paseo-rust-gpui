//! The commands and files that the box of an agent offers.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{Context, Window};
use paseo_client::Failure;
use paseo_client::files::folders::Found;
use paseo_completion::{File, Provided};
use paseo_composer::provider_label;
use paseo_composer_view::{Commands, Offers};
use paseo_protocol::{
    DirectorySuggestionsResponsePayloadEntriesItemKind as FileKind,
    ListCommandsResponsePayloadCommandsItem as Told,
    ListCommandsResponsePayloadCommandsItemKind as CommandKind, ProviderSnapshotEntry,
    ProviderSnapshotEntryStatus,
};

use crate::screens::Screens;

/// Older ones are asked for again when the user comes to the chat.
const FRESH: Duration = Duration::from_mins(10);
/// After a failure, it is tried again so often.
const TRIES: u32 = 3;
const FIRST_PAUSE: Duration = Duration::from_secs(1);

/// The commands of one agent. What came before stays while they are asked for again.
#[derive(Default)]
pub(crate) struct Catalog {
    shown: Commands,
    since: Option<Instant>,
    /// Which question is the last one. Answers to others do not count.
    round: u64,
    is_asking: bool,
    is_connected: bool,
    /// What was known of the provider last.
    provider: Option<ProviderSnapshotEntry>,
}

/// Whether other commands can be there after this change. Paseo asks again for those that failed
/// once the provider is ready, and for all when a provider that was ready changed.
fn matters(
    before: Option<&ProviderSnapshotEntry>,
    after: Option<&ProviderSnapshotEntry>,
    has_failed: bool,
) -> bool {
    let is_ready =
        |entry: &&ProviderSnapshotEntry| entry.status == ProviderSnapshotEntryStatus::Ready;
    let Some(before) = before.filter(is_ready) else {
        return has_failed && after.as_ref().is_some_and(is_ready);
    };
    after.is_none_or(|after| {
        before.status != after.status
            || before.enabled != after.enabled
            || before.source != after.source
            || before.models != after.models
            || before.modes != after.modes
            || before.default_mode_id != after.default_mode_id
    })
}

impl Catalog {
    /// Whether to ask the daemon now. `has_come` if the user just came to the chat.
    fn follow(
        &mut self,
        provider: Option<&ProviderSnapshotEntry>,
        is_connected: bool,
        has_come: bool,
        now: Instant,
    ) -> bool {
        let has_failed = matches!(self.shown, Commands::Failed(_));
        let has_changed = matters(self.provider.as_ref(), provider, has_failed);
        self.provider = provider.cloned();
        let is_back = is_connected && !self.is_connected;
        self.is_connected = is_connected;
        let is_fresh = self
            .since
            .is_some_and(|since| now.saturating_duration_since(since) < FRESH);
        is_connected && (has_changed || !self.is_asking && !is_fresh && (is_back || has_come))
    }

    fn ask(&mut self) -> u64 {
        self.round += 1;
        self.is_asking = true;
        self.round
    }

    fn told(&mut self, result: Result<Vec<Told>, Failure>, now: Instant) {
        self.is_asking = false;
        match result {
            Ok(commands) => {
                self.shown = Commands::Ready(provided(commands));
                self.since = Some(now);
            }
            Err(_) if matches!(self.shown, Commands::Ready(_)) => {}
            Err(why) => self.shown = Commands::Failed(why.to_string().into()),
        }
    }
}

/// Some daemons tell a command twice.
fn provided(commands: Vec<Told>) -> Rc<[Provided]> {
    let mut seen = BTreeSet::new();
    let commands = commands.into_iter();
    let commands = commands.filter(|command| seen.insert(command.name.clone()));
    let commands = commands.map(|command| Provided {
        is_skill: command.kind == Some(CommandKind::Skill),
        name: command.name,
        description: command.description,
        hint: command.argument_hint,
    });
    commands.collect()
}

pub(crate) fn files(found: Vec<Found>) -> Vec<File> {
    let files = found.into_iter().map(|found| File {
        is_folder: found.kind == FileKind::Directory,
        path: found.path,
    });
    files.collect()
}

impl Screens {
    /// What the box of an agent can offer now.
    pub(crate) fn offers(&self, id: &str) -> Offers {
        let agent = self.agent(id).map(|agent| &agent.said);
        let catalog = self.boxes.commands.get(id);
        Offers {
            commands: catalog.map_or_else(Commands::default, |own| own.shown.clone()),
            provider: agent
                .map(|agent| provider_label(self.providers_of(id), &agent.provider).to_owned()),
            // Nothing can archive the agent from here yet.
            has_own: false,
            has_files: agent.is_some_and(|agent| !agent.cwd.trim().is_empty()),
            is_connected: self.told.is_connected,
        }
    }

    /// Asks for the commands of an agent, if they are not known or may be others by now.
    pub(crate) fn follow_commands(
        &mut self,
        id: &str,
        has_come: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(provider) = self.agent(id).map(|agent| &agent.said.provider) else {
            return;
        };
        let providers = self.providers_of(id).unwrap_or_default();
        let entry = providers.iter().find(|entry| entry.provider == *provider);
        let entry = entry.cloned();
        let now = cx.background_executor().now();
        let catalog = self.boxes.commands.entry(id.to_owned()).or_default();
        if catalog.follow(entry.as_ref(), self.told.is_connected, has_come, now) {
            self.ask_for_commands(id, window, cx);
        }
    }

    /// Asks for them as if it was the first time.
    pub(crate) fn retry_commands(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let catalog = self.boxes.commands.entry(id.to_owned()).or_default();
        catalog.shown = Commands::Loading;
        catalog.since = None;
        self.ask_for_commands(id, window, cx);
        self.refresh_box(id, window, cx);
    }

    fn ask_for_commands(&mut self, id: &str, window: &Window, cx: &Context<Self>) {
        let catalog = self.boxes.commands.entry(id.to_owned()).or_default();
        let round = catalog.ask();
        let id = id.to_owned();
        cx.spawn_in(window, async move |screens, cx| {
            let mut pause = FIRST_PAUSE;
            let mut tries = 0;
            let result = loop {
                // The app may be closing, or it was asked again.
                let answer = screens.update(cx, |screens, _| {
                    let is_last = screens.boxes.commands.get(&id)?.round == round;
                    is_last.then(|| screens.daemon.list_commands(&id))
                });
                let Ok(Some(answer)) = answer else { return };
                let result = answer.await;
                if result.is_ok() || tries == TRIES {
                    break result;
                }
                tries += 1;
                cx.background_executor().timer(pause).await;
                pause *= 2;
            };
            // As above.
            let _ = screens.update_in(cx, |screens, window, cx| {
                let now = cx.background_executor().now();
                let catalog = screens.boxes.commands.get_mut(&id);
                if let Some(catalog) = catalog.filter(|own| own.round == round) {
                    catalog.told(result, now);
                    screens.refresh_box(&id, window, cx);
                }
            });
        })
        .detach();
    }

    /// Looks for files of the workspace that fit a text.
    pub(crate) fn search_files(
        &self,
        agent: &str,
        query: &str,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some(said) = self.agent(agent).map(|agent| &agent.said) else {
            return;
        };
        let answer = self.daemon.search_files(said.cwd.trim(), query);
        let query = query.to_owned();
        self.answer(agent, answer, window, cx, move |own, result, _, _, cx| {
            let result = result.map(files).map_err(|why| why.to_string());
            own.found_files(&query, result, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn provider(status: &str, mode: &str) -> ProviderSnapshotEntry {
        let entry = json!({ "provider": "mock", "status": status, "defaultModeId": mode });
        serde_json::from_value(entry).unwrap()
    }

    fn told(names: &[&str]) -> Vec<Told> {
        let commands = names
            .iter()
            .map(|name| json!({ "name": name, "description": "", "argumentHint": "" }));
        commands
            .map(|command| serde_json::from_value(command).unwrap())
            .collect()
    }

    #[test]
    fn they_are_asked_for_again_when_they_may_be_others() {
        let mut own = Catalog::default();
        let start = Instant::now();
        let ready = provider("ready", "ask");
        assert!(!own.follow(Some(&ready), false, true, start));
        assert!(own.follow(Some(&ready), true, false, start));
        own.ask();
        assert!(!own.follow(Some(&ready), true, true, start));
        own.told(Ok(told(&["fast"])), start);
        let later = start + FRESH;
        assert!(!own.follow(Some(&ready), true, true, start));
        assert!(!own.follow(Some(&ready), true, false, later));
        assert!(own.follow(Some(&ready), true, true, later));
        assert!(own.follow(Some(&provider("ready", "plan")), true, false, start));
        assert!(!own.follow(Some(&provider("ready", "plan")), true, false, start));
    }

    #[test]
    fn a_failure_only_shows_without_commands_and_goes_when_the_provider_is_ready() {
        let mut own = Catalog::default();
        let now = Instant::now();
        let loading = provider("loading", "ask");
        assert!(own.follow(Some(&loading), true, true, now));
        own.told(Err(Failure::Closed), now);
        assert!(matches!(own.shown, Commands::Failed(_)));
        assert!(!own.follow(Some(&loading), true, false, now));
        assert!(own.follow(Some(&provider("ready", "ask")), true, false, now));
        own.told(Ok(told(&["fast", "slow", "fast"])), now);
        own.told(Err(Failure::Closed), now);
        let Commands::Ready(commands) = &own.shown else {
            panic!("they are gone");
        };
        let names: Vec<_> = commands.iter().map(|command| &*command.name).collect();
        assert_eq!(names, ["fast", "slow"]);
    }
}
