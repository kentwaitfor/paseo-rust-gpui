//! The commands and files that the box of an agent offers.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Context, Entity, Window};
use paseo_client::Failure;
use paseo_client::files::folders::Found;
use paseo_completion::{File, Missing, Provided};
use paseo_composer::{Setup, provider_label};
use paseo_composer_view::{Commands, MessageBox, Offers};
use paseo_protocol::{
    DirectorySuggestionsResponsePayloadEntriesItemKind as FileKind,
    ListCommandsResponsePayloadCommandsItem as Told,
    ListCommandsResponsePayloadCommandsItemKind as CommandKind, ProviderSnapshotEntry,
    ProviderSnapshotEntryStatus,
};
use paseo_workspaces::{AgentId, AgentKey, Folder, FolderKey, HostId, OnHost};
use web_time::Instant;

use crate::daemon::Answer;
use crate::new_agent::path_of;
use crate::screens::Screens;

/// Older ones are asked for again when the user comes to the chat.
const FRESH: Duration = Duration::from_mins(10);
/// After a failure, it is tried again so often.
const TRIES: u32 = 3;
const FIRST_PAUSE: Duration = Duration::from_secs(1);

/// New agents stay known for so long after the answer.
const KEPT: Duration = Duration::from_mins(30);

/// Whose commands they are.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Whose {
    Agent(AgentKey),
    /// A new agent with this setup, in JSON. All that are set up alike have the same.
    New(OnHost<String>),
}

impl Whose {
    fn host(&self) -> &HostId {
        match self {
            Self::Agent(agent) => agent.host(),
            Self::New(setup) => setup.host(),
        }
    }

    fn new(host: &HostId, setup: &Setup) -> Self {
        let setup = serde_json::to_string(setup).unwrap_or_default();
        Self::New(OnHost::new(host.clone(), setup))
    }
}

/// The commands of one agent. What came before stays while they are asked for again.
#[derive(Default)]
pub(crate) struct Known {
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

impl Known {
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

    fn is_kept(&self, now: Instant) -> bool {
        let is_kept = |since| now.saturating_duration_since(since) < KEPT;
        self.is_asking || self.since.is_some_and(is_kept)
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
    pub(crate) fn offers(&self, id: &AgentKey) -> Offers {
        let agent = self.agent(id).map(|agent| &agent.said);
        Offers {
            commands: self.commands_of(&Whose::Agent(id.clone())),
            provider: agent
                .map(|agent| provider_label(self.providers_of(id), &agent.provider).to_owned()),
            has_own: agent.is_some(),
            has_files: agent.is_some_and(|agent| !agent.cwd.trim().is_empty()),
            is_connected: self.hosts.told(id.host()).is_connected,
        }
    }

    /// What the box of a new agent can offer now. Without a provider, it has no setup.
    pub(crate) fn offers_of_new(
        &self,
        folder: Option<&FolderKey>,
        setup: Option<&Setup>,
    ) -> Offers {
        let missing = if path_of(folder).trim().is_empty() {
            Missing::Project
        } else {
            Missing::Model
        };
        let providers = folder.and_then(|folder| self.providers.get(folder));
        let providers = providers.map(|all| &**all);
        let setup = folder.map(OnHost::host).zip(setup);
        Offers {
            commands: setup.map_or(Commands::Missing(missing), |(host, setup)| {
                self.commands_of(&Whose::new(host, setup))
            }),
            provider: setup.map(|(_, setup)| provider_label(providers, &setup.provider).to_owned()),
            // They are about an agent that exists.
            has_own: false,
            has_files: setup.is_some(),
            is_connected: self.told().is_connected,
        }
    }

    fn commands_of(&self, whose: &Whose) -> Commands {
        let known = self.boxes.commands.get(whose);
        known.map_or_else(Commands::default, |own| own.shown.clone())
    }

    /// The commands of its provider, without the slash.
    pub(crate) fn names_of_commands(&self, agent: &AgentKey) -> Vec<String> {
        match self.commands_of(&Whose::Agent(agent.clone())) {
            Commands::Ready(commands) => commands.iter().map(|own| own.name.clone()).collect(),
            _ => Vec::new(),
        }
    }

    /// Asks for the commands of an agent, if they are not known or may be others by now.
    pub(crate) fn follow_commands(
        &mut self,
        id: &AgentKey,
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
        let whose = Whose::Agent(id.clone());
        let is_connected = self.hosts.told(id.host()).is_connected;
        let known = self.boxes.commands.entry(whose.clone()).or_default();
        if known.follow(entry.as_ref(), is_connected, has_come, now) {
            self.ask_for_commands(whose, id.id(), None, window, cx);
        }
    }

    /// The same for a new agent. Its commands are only asked for while the user writes one.
    pub(crate) fn follow_commands_of_new(
        &mut self,
        draft: &str,
        setup: &Setup,
        has_come: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self.folder_of_new(draft) else {
            return;
        };
        let providers = self.providers.get(&folder.beside(Folder::new(&*setup.cwd)));
        let mut providers = providers.into_iter().flat_map(|all| all.iter());
        let entry = providers.find(|entry| entry.provider == setup.provider);
        let entry = entry.cloned();
        let now = cx.background_executor().now();
        let whose = Whose::new(folder.host(), setup);
        self.boxes.commands.retain(|own, known| {
            matches!(own, Whose::Agent(_)) || *own == whose || known.is_kept(now)
        });
        let is_connected = self.hosts.told(folder.host()).is_connected;
        let known = self.boxes.commands.entry(whose.clone()).or_default();
        if known.follow(entry.as_ref(), is_connected, has_come, now) {
            self.ask_for_commands(whose, &AgentId::new(draft), Some(setup.clone()), window, cx);
        }
    }

    /// Asks for them as if it was the first time.
    pub(crate) fn retry_commands(
        &mut self,
        id: &AgentKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.retry(Whose::Agent(id.clone()), id.id(), None, window, cx);
    }

    pub(crate) fn retry_commands_of_new(
        &mut self,
        draft: &str,
        setup: Setup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self.folder_of_new(draft) else {
            return;
        };
        let whose = Whose::new(folder.host(), &setup);
        self.retry(whose, &AgentId::new(draft), Some(setup), window, cx);
    }

    fn retry(
        &mut self,
        whose: Whose,
        id: &AgentId,
        setup: Option<Setup>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let known = self.boxes.commands.entry(whose.clone()).or_default();
        known.shown = Commands::Loading;
        known.since = None;
        self.ask_for_commands(whose, id, setup, window, cx);
        self.refresh_boxes(window, cx);
    }

    fn ask_for_commands(
        &mut self,
        whose: Whose,
        id: &AgentId,
        setup: Option<Setup>,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let known = self.boxes.commands.entry(whose.clone()).or_default();
        let round = known.ask();
        let id = id.clone();
        cx.spawn_in(window, async move |screens, cx| {
            let mut pause = FIRST_PAUSE;
            let mut tries = 0;
            let result = loop {
                // The app may be closing, or it was asked again.
                let answer = screens.update(cx, |screens, _| {
                    let is_last = screens.boxes.commands.get(&whose)?.round == round;
                    let daemon = screens.hosts.daemon(whose.host())?;
                    is_last.then(|| daemon.list_commands(&id, setup.as_ref()))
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
                let known = screens.boxes.commands.get_mut(&whose);
                if let Some(known) = known.filter(|own| own.round == round) {
                    known.told(result, now);
                    screens.refresh_boxes(window, cx);
                    // They are links in its chat.
                    screens.show_chats(window, cx);
                }
            });
        })
        .detach();
    }

    /// Looks for files of a folder that fit a text, for a box.
    pub(crate) fn search_files(
        &self,
        own: &Entity<MessageBox>,
        folder: &FolderKey,
        query: &str,
        cx: &Context<Self>,
    ) {
        let Some((daemon, folder)) = self.hosts.daemon_of(folder) else {
            return;
        };
        let answer = daemon.search_files(folder.as_str().trim(), query);
        let query = query.to_owned();
        tell(own, answer, cx, move |own, result, cx| {
            let result = result.map(files).map_err(|why| why.to_string());
            own.found_files(&query, result, cx);
        });
    }

    /// The same for the issues and pull requests of its repository.
    pub(crate) fn search_references(
        &self,
        own: &Entity<MessageBox>,
        folder: &FolderKey,
        text: &str,
        cx: &Context<Self>,
    ) {
        let Some((daemon, folder)) = self.hosts.daemon_of(folder) else {
            return;
        };
        let answer = daemon.search_references(folder.as_str().trim(), text);
        let text = text.to_owned();
        tell(own, answer, cx, move |own, result, cx| {
            own.found_references(&text, result.ok(), cx);
        });
    }
}

/// Lets `take` tell a box what the daemon said, if it is still there.
fn tell<T: 'static>(
    own: &Entity<MessageBox>,
    answer: Answer<T>,
    cx: &Context<Screens>,
    take: impl FnOnce(&mut MessageBox, Result<T, Failure>, &mut Context<MessageBox>) + 'static,
) {
    let own = own.downgrade();
    cx.spawn(async move |_, cx| {
        let result = answer.await;
        let _ = own.update(cx, |own, cx| take(own, result, cx));
    })
    .detach();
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
        let mut own = Known::default();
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
        let mut own = Known::default();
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
