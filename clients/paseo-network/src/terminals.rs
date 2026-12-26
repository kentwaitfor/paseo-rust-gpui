//! The terminals of a workspace: which there are, and making, renaming and closing them.

use paseo_client::Failure;
use paseo_client::terminals::{List, Place, Shown, Terminal};
use paseo_protocol::{
    CloseItemsRequestMessage, CreateTerminalRequest, KillTerminalRequest, RenameTerminalRequest,
    StartWorkspaceScriptRequest, TerminalDefaultColors,
};
use tokio::sync::watch;

use crate::client::Client;
use crate::prompts::refused;

/// What to start in a new terminal.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewTerminal {
    pub name: Option<String>,
    /// The user's shell if there is none.
    pub command: Option<String>,
    pub args: Option<Vec<String>>,
    /// What a program hears that asks for the colors.
    pub colors: Option<TerminalDefaultColors>,
}

impl Client {
    /// Keeps the terminals of a workspace up to date for as long as somebody has this, over all
    /// connections to come.
    pub fn terminals(&self, place: Place) -> WorkspaceTerminals {
        let watched = place.clone();
        self.with_terminals(move |terminals, connection, now| {
            terminals.watch(now, connection, &watched);
        });
        WorkspaceTerminals {
            place,
            shown: self.terminals.clone(),
            seen: List::default(),
            client: self.clone(),
        }
    }

    /// Starts a terminal. `None` if the daemon made none and does not say why.
    pub async fn create_terminal(
        &self,
        place: &Place,
        new: NewTerminal,
    ) -> Result<Option<Terminal>, Failure> {
        let asked = CreateTerminalRequest {
            r#type: Default::default(),
            cwd: place.folder.clone(),
            workspace_id: Some(place.workspace.clone()),
            name: new.name,
            agent_id: None,
            command: new.command,
            args: new.args,
            default_colors: new.colors,
            size: None,
            request_id: String::new(),
        };
        let answer = self.ask(asked).await?;
        let made = answer.payload.terminal.as_ref().map(Terminal::from);
        let error = answer.payload.error.as_ref();
        if let Some(error) = error.filter(|error| made.is_none() && !error.is_empty()) {
            return Err(refused::<CreateTerminalRequest>(error.clone()));
        }
        let (place, terminal) = (place.clone(), made.clone());
        self.with_terminals(move |terminals, connection, now| {
            if let Some(terminal) = terminal {
                terminals.created(&place, terminal);
            }
            terminals.refresh(now, connection);
        });
        Ok(made)
    }

    pub async fn rename_terminal(&self, id: &str, title: &str) -> Result<(), Failure> {
        let asked = RenameTerminalRequest {
            r#type: Default::default(),
            terminal_id: id.into(),
            title: title.trim().into(),
            request_id: String::new(),
        };
        let answer = self.ask(asked).await?;
        if !answer.payload.success {
            let error = answer.payload.error.clone();
            let error = error.unwrap_or_else(|| "Failed to rename terminal".into());
            return Err(refused::<RenameTerminalRequest>(error));
        }
        self.refresh_terminals();
        Ok(())
    }

    /// Ends the program in a terminal. The terminal is gone from the list at once, and comes back
    /// if the daemon does not close it. Let this run to its end.
    pub async fn close_terminal(&self, id: &str) -> Result<(), Failure> {
        let closed = id.to_owned();
        self.with_terminals(move |terminals, _, _| terminals.close(&closed));
        let result = self.kill(id, || "Unable to close terminal".into()).await;
        if result.is_err() {
            self.refresh_terminals();
        }
        result
    }

    /// As [`Self::close_terminal`], for several at once. If that fails, they come back only when
    /// the daemon tells its terminals anew, as in Paseo.
    pub async fn close_terminals(&self, ids: Vec<String>) -> Result<(), Failure> {
        let closed = ids.clone();
        self.with_terminals(move |terminals, _, _| {
            for id in &closed {
                terminals.close(id);
            }
        });
        let asked = CloseItemsRequestMessage {
            r#type: Default::default(),
            agent_ids: Some(Vec::new()),
            terminal_ids: Some(ids),
            request_id: String::new(),
        };
        self.ask(asked).await.map(drop)
    }

    /// Starts a script of a workspace. Gives the ID of its terminal, if the daemon tells it.
    pub async fn start_script(
        &self,
        workspace: &str,
        script: &str,
    ) -> Result<Option<String>, Failure> {
        let asked = StartWorkspaceScriptRequest {
            r#type: Default::default(),
            workspace_id: workspace.into(),
            script_name: script.into(),
            request_id: String::new(),
        };
        let answer = self.ask(asked).await?.payload.clone();
        if let Some(error) = answer.error.filter(|error| !error.is_empty()) {
            return Err(refused::<StartWorkspaceScriptRequest>(error));
        }
        self.refresh_terminals();
        Ok(answer.terminal_id.filter(|id| !id.is_empty()))
    }

    /// Stops a script by the terminal that it runs in, which stays in the list until the daemon
    /// says otherwise.
    pub async fn stop_script(&self, script: &str, terminal: &str) -> Result<(), Failure> {
        self.kill(terminal, || format!("Failed to stop {script}"))
            .await
    }

    async fn kill(&self, id: &str, problem: impl FnOnce() -> String) -> Result<(), Failure> {
        let asked = KillTerminalRequest {
            r#type: Default::default(),
            terminal_id: id.into(),
            request_id: String::new(),
        };
        let answer = self.ask(asked).await?;
        if answer.payload.success {
            return Ok(());
        }
        Err(refused::<KillTerminalRequest>(problem()))
    }

    fn refresh_terminals(&self) {
        self.with_terminals(|terminals, connection, now| terminals.refresh(now, connection));
    }
}

/// The terminals of one workspace. Dropping it ends that.
pub struct WorkspaceTerminals {
    place: Place,
    shown: watch::Receiver<Shown>,
    /// What [`Self::changed`] gave last.
    seen: List,
    client: Client,
}

impl WorkspaceTerminals {
    pub fn place(&self) -> &Place {
        &self.place
    }

    pub fn shown(&self) -> List {
        self.shown.borrow().get(&self.place)
    }

    /// Waits until there is something else to see. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<List> {
        loop {
            // Also when a list of another workspace changed.
            let now = self.shown.borrow_and_update().get(&self.place);
            if now != self.seen {
                self.seen = now.clone();
                return Some(now);
            }
            self.shown.changed().await.ok()?;
        }
    }
}

impl Drop for WorkspaceTerminals {
    fn drop(&mut self) {
        let place = self.place.clone();
        self.client
            .with_terminals(move |terminals, connection, now| {
                terminals.unwatch(now, connection, &place);
            });
    }
}
