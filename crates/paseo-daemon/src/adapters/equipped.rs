//! A provider whose agents get the daemon's own tools.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;
use paseo_core::agents::{
    About, Answer, Catalog, Change, Command, Config, Earlier, Prompt, RemoteServer, Request,
    Session, Setting, ToolServer,
};
use paseo_core::timeline::Item;
use serde_json::{Map, Value};

use crate::agent_keys::{AgentKey, AgentKeys, Holder};
use crate::agent_tools::{Rules, Switches};
use crate::catalogs::Providers;
use crate::providers::{
    Changed, Checker, Extent, Handle, Installation, Levels, Opened, Opening, Pages, Past, Provider,
    ProviderError, Rewound, Search, Updater,
};

/// The name that agents know the daemon's tools by.
pub const NAME: &str = "paseo";

/// Where the tools are, and the secrets for them.
#[derive(Clone)]
pub struct Door {
    pub url: String,
    pub keys: Arc<AgentKeys>,
}

/// Gives the tools to the agents of every provider that the user leaves them on for.
pub fn providers(all: Providers, settings: &Map<String, Value>, door: &Door) -> Providers {
    let equip = |(id, provider): (String, Arc<dyn Provider>)| {
        let rules = Rules::read(settings, Some(&id));
        if !rules.is_on() || !Switches::read(settings).are_served {
            return (id, provider);
        }
        let equipped = Equipped {
            id: id.clone(),
            provider,
            door: door.clone(),
        };
        (id, Arc::new(equipped) as Arc<dyn Provider>)
    };
    all.into_iter().map(equip).collect()
}

struct Equipped {
    id: String,
    provider: Arc<dyn Provider>,
    door: Door,
}

impl Equipped {
    /// Adds the tools, unless the user gave the agent a server with the same name. The secret goes
    /// to the provider only, and never into what is saved.
    fn equip(&self, opening: &mut Opening) -> Option<AgentKey> {
        let nobody = opening.passing || opening.agent.is_empty();
        if nobody || !self.provider.takes_tool_servers() {
            return None;
        }
        let servers = opening.config.tool_servers.get_or_insert_default();
        if servers.contains_key(NAME) {
            return None;
        }
        let key = self.door.keys.make(Holder {
            agent: opening.agent.clone(),
            provider: self.id.clone(),
        });
        let secret = format!("Bearer {}", key.secret());
        let server = ToolServer::Http(RemoteServer {
            url: self.door.url.clone(),
            headers: Some([("Authorization".into(), secret)].into()),
            always_load: None,
        });
        servers.insert(NAME.into(), server);
        opening.has_own_tools = true;
        Some(key)
    }
}

impl Provider for Equipped {
    fn about(&self) -> About {
        self.provider.about()
    }

    fn catalog<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        self.provider.catalog(cwd)
    }

    fn offers_same_everywhere(&self) -> bool {
        self.provider.offers_same_everywhere()
    }

    fn reopens_in_turn(&self) -> bool {
        self.provider.reopens_in_turn()
    }

    fn answered_in_vain(&self, request: &str) -> Result<(), ProviderError> {
        self.provider.answered_in_vain(request)
    }

    fn gives_up_calls(&self) -> bool {
        self.provider.gives_up_calls()
    }

    fn tells_of_opening(&self) -> bool {
        self.provider.tells_of_opening()
    }

    fn is_slow_to_ask(&self) -> bool {
        self.provider.is_slow_to_ask()
    }

    fn program(&self) -> Option<PathBuf> {
        self.provider.program()
    }

    fn is_there(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        self.provider.is_there()
    }

    fn open(&self, mut opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        Box::pin(async move {
            let key = self.equip(&mut opening);
            let opened = self.provider.open(opening).await?;
            let Some(key) = key else {
                return Ok(opened);
            };
            Ok(Opened {
                handle: Arc::new(Holding {
                    handle: opened.handle,
                    key: Mutex::new(Some(key)),
                }),
                ..opened
            })
        })
    }

    fn settings_before<'a>(
        &'a self,
        config: &'a Config,
    ) -> BoxFuture<'a, Result<Option<Vec<Setting>>, ProviderError>> {
        self.provider.settings_before(config)
    }

    fn options(&self, own: Map<String, Value>) -> Map<String, Value> {
        self.provider.options(own)
    }

    fn check(&self, own: &Map<String, Value>) -> Result<(), ProviderError> {
        self.provider.check(own)
    }

    fn asks_nobody(&self, options: &Map<String, Value>) -> bool {
        self.provider.asks_nobody(options)
    }

    fn silencer(&self) -> Option<&'static str> {
        self.provider.silencer()
    }

    fn modernize(&self, mode: &mut Option<String>, options: &mut Map<String, Value>) {
        self.provider.modernize(mode, options);
    }

    fn takes_tool_servers(&self) -> bool {
        self.provider.takes_tool_servers()
    }

    fn takes_instructions(&self) -> bool {
        self.provider.takes_instructions()
    }

    fn thinking(&self, model: &str) -> Option<Levels> {
        self.provider.thinking(model)
    }

    fn earlier(
        &self,
        search: Search,
    ) -> BoxFuture<'_, Result<Option<Vec<Earlier>>, ProviderError>> {
        self.provider.earlier(search)
    }

    fn past<'a>(
        &'a self,
        session: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Past>, ProviderError>> {
        self.provider.past(session, cwd)
    }

    fn replay<'a>(
        &'a self,
        session: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Past, ProviderError>> {
        self.provider.replay(session, cwd)
    }

    fn pages(&self) -> Option<Pages> {
        self.provider.pages()
    }

    fn inspect(&self) -> BoxFuture<'_, Result<Installation, ProviderError>> {
        self.provider.inspect()
    }

    fn checker(&self) -> Option<&dyn Checker> {
        self.provider.checker()
    }

    fn updater(&self) -> Option<&dyn Updater> {
        self.provider.updater()
    }

    fn report(&self) -> BoxFuture<'_, Option<String>> {
        self.provider.report()
    }

    fn put_away<'a>(
        &'a self,
        session: &'a Session,
        away: bool,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        self.provider.put_away(session, away)
    }
}

/// An open conversation with its secret, which ends first.
struct Holding {
    handle: Arc<dyn Handle>,
    key: Mutex<Option<AgentKey>>,
}

impl Handle for Holding {
    fn prompt<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        self.handle.prompt(turn, prompt)
    }

    fn can_steer(&self) -> bool {
        self.handle.can_steer()
    }

    fn steer<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<bool, ProviderError>> {
        self.handle.steer(turn, prompt)
    }

    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        self.handle.interrupt(turn)
    }

    fn end_program<'a>(&'a self, turn: &'a str) -> Option<BoxFuture<'a, ()>> {
        self.handle.end_program(turn)
    }

    fn answer<'a>(
        &'a self,
        request: &'a str,
        answer: &'a Answer,
    ) -> BoxFuture<'a, Result<Option<Prompt>, ProviderError>> {
        self.handle.answer(request, answer)
    }

    fn change<'a>(&'a self, change: &'a Change) -> BoxFuture<'a, Result<Changed, ProviderError>> {
        self.handle.change(change)
    }

    fn commands(&self) -> BoxFuture<'_, Result<Option<Vec<Command>>, ProviderError>> {
        self.handle.commands()
    }

    fn aside<'a>(&'a self, text: &'a str) -> Option<BoxFuture<'a, Option<String>>> {
        self.handle.aside(text)
    }

    fn rewind<'a>(
        &'a self,
        message: &'a str,
        extent: Extent,
    ) -> BoxFuture<'a, Result<Rewound, ProviderError>> {
        self.handle.rewind(message, extent)
    }

    fn messages(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>> {
        self.handle.messages()
    }

    fn stop_work<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        self.handle.stop_work(id)
    }

    fn waiting(&self) -> Vec<Request> {
        self.handle.waiting()
    }

    fn can_stop(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        self.handle.can_stop()
    }

    fn stays_after_end(&self) -> bool {
        self.handle.stays_after_end()
    }

    fn is_over(&self) -> bool {
        self.handle.is_over()
    }

    fn repeated(&self) -> Option<Vec<Item>> {
        self.handle.repeated()
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        // Taking it out is one step, so it is whole after a panic.
        let mut key = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        drop(key.take());
        self.handle.close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names what it was asked to go back to.
    struct Inner;

    impl Handle for Inner {
        fn prompt<'a>(
            &'a self,
            _turn: &'a str,
            _prompt: &'a Prompt,
        ) -> BoxFuture<'a, Result<(), ProviderError>> {
            unreachable!()
        }

        fn can_steer(&self) -> bool {
            false
        }

        fn steer<'a>(
            &'a self,
            _turn: &'a str,
            _prompt: &'a Prompt,
        ) -> BoxFuture<'a, Result<bool, ProviderError>> {
            unreachable!()
        }

        fn interrupt<'a>(&'a self, _turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
            unreachable!()
        }

        fn answer<'a>(
            &'a self,
            _request: &'a str,
            _answer: &'a Answer,
        ) -> BoxFuture<'a, Result<Option<Prompt>, ProviderError>> {
            unreachable!()
        }

        fn change<'a>(
            &'a self,
            _change: &'a Change,
        ) -> BoxFuture<'a, Result<Changed, ProviderError>> {
            unreachable!()
        }

        fn rewind<'a>(
            &'a self,
            message: &'a str,
            _extent: Extent,
        ) -> BoxFuture<'a, Result<Rewound, ProviderError>> {
            Box::pin(async move { Err(ProviderError(format!("asked for {message}"))) })
        }

        fn messages(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>> {
            Box::pin(async { Ok(vec!["m1".into()]) })
        }
    }

    #[tokio::test]
    async fn an_agent_with_the_tools_can_go_back() {
        let holding = Holding {
            handle: Arc::new(Inner),
            key: Mutex::new(None),
        };
        assert_eq!(holding.messages().await.unwrap(), ["m1"]);
        let Err(error) = holding.rewind("m1", Extent::Conversation).await else {
            panic!("the inner conversation was not asked");
        };
        assert_eq!(error.0, "asked for m1");
    }
}
