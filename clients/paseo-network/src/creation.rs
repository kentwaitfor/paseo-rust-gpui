//! Starting agents, making workspaces, and forking chats.

use paseo_client::Failure;
use paseo_client::creation::{
    self, Boundary, Creation, Fork, MadeWorkspace, NewAgent, NewWorkspace, Progress, Request,
    ask_for_fork, follow,
};
use paseo_client::prompts::{Draft, Pictures};
use paseo_protocol::{
    AgentForkContextRequestMessage, AgentSnapshotPayload, CreationSnapshotWorkspace,
    WorkspaceCreateRequest,
};

use crate::client::{Client, Event, News};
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
            Request::Kept(request) => self.create(*request, |_| {}).await?,
            Request::Once(request) => creation::made_at_once(&*self.ask(*request).await?)?,
        };
        self.show_agent(&new, &agent);
        self.settled().await?;
        Ok(agent)
    }

    /// Makes a workspace, perhaps with an agent in it. `ready` gets the workspace as soon as it is
    /// there, which can be long before the agent is. If the connection goes away meanwhile, this
    /// waits for the next one and goes on there.
    pub async fn create_workspace(
        &self,
        new: NewWorkspace,
        ready: impl FnOnce(&CreationSnapshotWorkspace),
    ) -> Result<MadeWorkspace, Failure> {
        let Some(server) = self.status().server else {
            return Err(Failure::NotAsked("Host is not connected".into()));
        };
        new.check(&server)?;
        let mut ready = Some(ready);
        let mut show = |workspace: &CreationSnapshotWorkspace| {
            if let Some(ready) = ready.take() {
                self.accept_workspace(workspace.clone(), new.agent.is_some());
                ready(workspace);
            }
        };
        if !NewWorkspace::is_kept(&server) {
            let answer = self.ask(new.first_request(&server)).await?;
            let mut made = WorkspaceCreateRequest::made(&answer)?;
            show(&made.workspace);
            if let Some(agent) = new.agent_in(&made.workspace) {
                made.agent = Some(self.start_agent(agent).await?);
            }
            return Ok(made);
        }
        let pictures = match &new.agent {
            Some(agent) => self.prepare_pictures(&agent.prompt).await?,
            None => Pictures::Kept(vec![]),
        };
        let seen = |state: Progress<'_>| state.workspace.into_iter().for_each(&mut show);
        let made = self.create(new.request(pictures), seen).await?;
        show(&made.workspace);
        if let Some(wanted) = &new.agent {
            let Some(agent) = &made.agent else {
                let error = "Workspace creation returned no agent".to_owned();
                return Err(refused::<WorkspaceCreateRequest>(error));
            };
            self.show_agent(wanted, agent);
        }
        self.settled().await?;
        Ok(made)
    }

    /// Shows an agent that the daemon just made, with its first prompt.
    fn show_agent(&self, wanted: &NewAgent, agent: &AgentSnapshotPayload) {
        self.accept_agent(agent.clone());
        if !wanted.prompt.is_empty() {
            let prompt = Draft {
                text: wanted.prompt.text.trim().into(),
                ..wanted.prompt.clone()
            };
            self.show_prompt(&agent.id, &wanted.message_id(), prompt);
        }
    }

    /// Lets the daemon create something once, however often the connection goes away. `seen` hears
    /// how far it is.
    pub(crate) async fn create<C: Creation>(
        &self,
        asked: C,
        mut seen: impl FnMut(Progress<'_>),
    ) -> Result<C::Made, Failure> {
        let mut news = self.follow();
        let mut answer = Box::pin(self.ask(asked.clone()));
        let answer = loop {
            tokio::select! {
                answer = &mut answer => break answer,
                Some(news) = news.recv() => {
                    if let News::Message(message) = &news
                        && let Some(state) = Progress::of(message)
                        && state.key == asked.key()
                    {
                        seen(state);
                    }
                }
            }
        };
        match answer {
            Ok(answer) => C::made(&answer),
            Err(Failure::Lost { .. }) => self.find_out(asked, seen).await,
            Err(failure) => Err(failure),
        }
    }

    /// Finds out what became of a request without an answer. The daemon gets it again only when it
    /// does not know it, and under the same key.
    async fn find_out<C: Creation>(
        &self,
        asked: C,
        mut seen: impl FnMut(Progress<'_>),
    ) -> Result<C::Made, Failure> {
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
            let state = match &event {
                Event::Snapshot(answer) => {
                    if let Some(error) = said(answer.payload.error.clone()) {
                        return Err(refused::<C>(error));
                    }
                    let Some(state) = &answer.payload.snapshot else {
                        again = Some(ask());
                        continue;
                    };
                    Some(state.into())
                }
                Event::Update(message) => Progress::of(message),
                // Only terminals send them.
                Event::Bytes(_) => None,
            };
            if let Some(state) = state {
                seen(state);
                if let Some(made) = C::made_so_far(state) {
                    return made;
                }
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
