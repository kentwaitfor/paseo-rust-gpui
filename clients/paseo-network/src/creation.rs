//! Starting agents, and forking chats.

use paseo_client::Failure;
use paseo_client::creation::{
    self, Boundary, Creation, Fork, NewAgent, Progress, Request, ask_for_fork, follow,
};
use paseo_client::prompts::Draft;
use paseo_protocol::{AgentForkContextRequestMessage, AgentSnapshotPayload};

use crate::client::{Client, Event};
use crate::prompts::{broken, refused, said};

impl Client {
    /// Starts an agent, and shows it with its first prompt. If the connection goes away meanwhile,
    /// this waits for the next one and goes on there.
    pub async fn start_agent(&self, new: NewAgent) -> Result<AgentSnapshotPayload, Failure> {
        let Some(server) = self.status().server else {
            return Err(Failure::NotAsked("Host disconnected".into()));
        };
        let pictures = self.prepare_pictures(&new.prompt).await?;
        let agent = match new.request(pictures, &server) {
            Request::Kept(request) => self.create(*request).await?,
            Request::Once(request) => creation::made_at_once(&*self.ask(*request).await?)?,
        };
        self.accept_agent(agent.clone());
        if !new.prompt.is_empty() {
            let prompt = Draft {
                text: new.prompt.text.trim().into(),
                ..new.prompt.clone()
            };
            self.show_prompt(&agent.id, &new.message_id(), prompt);
        }
        self.settled().await?;
        Ok(agent)
    }

    /// Lets the daemon create something once, however often the connection goes away.
    pub(crate) async fn create<C: Creation>(&self, asked: C) -> Result<C::Made, Failure> {
        match self.ask(asked.clone()).await {
            Ok(answer) => C::made(&answer),
            Err(Failure::Lost { .. }) => self.find_out(asked).await,
            Err(failure) => Err(failure),
        }
    }

    /// Finds out what became of a request without an answer. The daemon gets it again only when it
    /// does not know it, and under the same key.
    async fn find_out<C: Creation>(&self, asked: C) -> Result<C::Made, Failure> {
        let mut news = self.subscribe(follow(&asked));
        let ask = || Box::pin(self.ask(asked.clone()));
        let mut again = false.then(ask);
        loop {
            let event = tokio::select! {
                answer = async { again.as_mut().expect("it is there").await }, if again.is_some() => {
                    again = None;
                    match answer {
                        Ok(answer) => return C::made(&answer),
                        // The subscription tells more after the next connection.
                        Err(Failure::Lost { .. }) => continue,
                        Err(failure) => return Err(failure),
                    }
                }
                event = news.next() => event.ok_or(Failure::Closed)??,
            };
            let made = match &event {
                Event::Snapshot(answer) => {
                    if let Some(error) = said(answer.payload.error.clone()) {
                        return Err(refused::<C>(error));
                    }
                    let Some(state) = &answer.payload.snapshot else {
                        again = Some(ask());
                        continue;
                    };
                    C::made_so_far(state.into())
                }
                Event::Update(message) => Progress::of(message).and_then(C::made_so_far),
                // Only terminals send these.
                Event::Bytes(_) => None,
            };
            if let Some(made) = made {
                return made;
            }
        }
    }

    /// Gets what a new agent has to know to go on from a chat.
    pub async fn fork_context(&self, agent: &str, boundary: Boundary) -> Result<Fork, Failure> {
        type Asked = AgentForkContextRequestMessage;

        let asked = ask_for_fork(agent, boundary, self.status().server.as_deref())?;
        let answer = self.ask(asked).await?;
        let payload = &answer.payload;
        if let Some(error) = said(payload.error.clone()) {
            return Err(refused::<Asked>(error));
        }
        Ok(Fork {
            attachment: payload.attachment.clone().ok_or_else(broken::<Asked>)?,
            count: payload.item_count,
        })
    }
}
