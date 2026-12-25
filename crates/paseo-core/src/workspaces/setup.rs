//! How far the commands came that prepare a new worktree.

use std::time::Duration;

use serde::Deserialize;

use super::{Checkout, Workspace, Workspaces};
use crate::git::Source;

mod output;

use output::{End, Log};
pub use output::{shown, without_codes};

/// The field of a saved workspace that says whose code it has.
const SOURCE: &str = "untrustedSource";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Running,
    Completed,
    Failed,
    /// The user has to look at somebody else's code first.
    Blocked,
}

/// The commands of one worktree, as far as they came.
#[derive(Debug, Clone, PartialEq)]
pub struct Setup {
    /// The folder of the worktree.
    pub root: String,
    pub branch: String,
    pub stage: Stage,
    pub commands: Vec<Command>,
    pub error: Option<String>,
    /// Whose code it is, if that keeps the commands from running.
    pub blocked_by: Option<Source>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub line: String,
    pub folder: String,
    pub log: Log,
    errors: End,
    /// `None` while it runs, and if it did not end by itself.
    pub code: Option<i32>,
    pub took: Duration,
}

/// Where a command writes something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Output,
    Errors,
}

impl Setup {
    pub fn of(workspace: &Workspace) -> Self {
        let root = workspace.worktree_root.as_ref().unwrap_or(&workspace.cwd);
        let blocked_by = workspace.untrusted_source();
        Self {
            root: root.clone(),
            branch: workspace.branch.clone().unwrap_or_default(),
            stage: match blocked_by {
                Some(_) => Stage::Blocked,
                None => Stage::Running,
            },
            commands: vec![],
            error: None,
            blocked_by,
        }
    }

    /// What clients show beside the workspace. Nothing if there was nothing to do.
    pub fn summary(&self) -> Option<Stage> {
        let is_plain = matches!(self.stage, Stage::Running | Stage::Completed);
        let has_news = !is_plain || self.error.is_some() || !self.commands.is_empty();
        has_news.then_some(self.stage)
    }

    pub fn begin(&mut self, line: &str, folder: &str) {
        self.commands.push(Command {
            line: line.to_owned(),
            folder: folder.to_owned(),
            log: Log::default(),
            errors: End::default(),
            code: None,
            took: Duration::ZERO,
        });
    }

    /// The last command wrote this.
    pub fn write(&mut self, stream: Stream, text: &str) {
        let text = without_codes(text);
        let Some(command) = self.commands.last_mut() else {
            return;
        };
        command.log.write(&text);
        if stream == Stream::Errors {
            command.errors.write(&text);
        }
    }

    /// The last command ended. Returns why the next one may not start.
    pub fn end(&mut self, code: Option<i32>, took: Duration) -> Result<(), String> {
        let Some(command) = self.commands.last_mut() else {
            return Ok(());
        };
        command.code = code;
        command.took = took;
        if code == Some(0) {
            return Ok(());
        }
        let (line, errors) = (&command.line, &command.errors);
        let why = format!("Worktree setup command failed: {line}\n{errors}");
        Err(why.trim().to_owned())
    }

    pub fn complete(&mut self) {
        self.stage = Stage::Completed;
    }

    pub fn fail(&mut self, why: String) {
        self.stage = Stage::Failed;
        self.error = Some(why);
    }
}

impl Workspace {
    /// Somebody else's repository, from which its code comes, as long as the user did not allow it to
    /// run.
    pub fn untrusted_source(&self) -> Option<Source> {
        Source::deserialize(self.extra.get(SOURCE)?).ok()
    }

    /// Nothing of its code runs from now on, until the user allows it.
    pub fn distrust(&mut self, source: &Source) {
        if let Ok(source) = serde_json::to_value(source) {
            self.extra.insert(SOURCE.into(), source);
        }
    }

    /// The user allows the code to run. `false` if that was so before.
    pub fn trust(&mut self) -> bool {
        self.extra.shift_remove(SOURCE).is_some()
    }
}

impl Workspaces {
    /// Whose code is in a checkout, if the user does not trust it. `None` if nothing says whether they do.
    pub(super) fn source_at(&self, folder: &str, checkout: &Checkout) -> Option<Option<Source>> {
        let root = match checkout {
            Checkout::Git { root, ours, .. } => {
                let noted = ours.as_ref().and_then(|ours| ours.untrusted.clone());
                if noted.is_some() {
                    return Some(noted);
                }
                root
            }
            Checkout::None => folder,
        };
        let is_here = |one: &&Workspace| {
            let there = one.worktree_root.as_ref().unwrap_or(&one.cwd);
            there == root && self.is_active(one)
        };
        let mut here = self.workspaces.iter().filter(is_here).peekable();
        here.peek()?;
        Some(here.find_map(Workspace::untrusted_source))
    }

    /// While a workspace was away, the user can have allowed its code to run in another one, or the other way round.
    pub(super) fn hear_of_source(&mut self, index: usize, checkout: &Checkout) {
        let folder = &self.workspaces[index].cwd;
        let Some(source) = self.source_at(folder, checkout) else {
            return;
        };
        let workspace = &mut self.workspaces[index];
        match source {
            Some(source) if workspace.untrusted_source().is_none() => workspace.distrust(&source),
            Some(_) => {}
            None => {
                workspace.trust();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn workspace(source: serde_json::Value) -> Workspace {
        let mut workspace = json!({
            "workspaceId": "w", "projectId": "p", "cwd": "/trees/a/app", "kind": "worktree",
            "displayName": "a", "branch": "a", "worktreeRoot": "/trees/a", "archivedAt": null,
            "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z",
        });
        workspace["untrustedSource"] = source;
        serde_json::from_value(workspace).unwrap()
    }

    #[test]
    fn a_setup_without_commands_is_not_worth_a_mention() {
        let mut setup = Setup::of(&workspace(json!(null)));
        assert_eq!((setup.stage, setup.summary()), (Stage::Running, None));
        assert_eq!((&*setup.root, &*setup.branch), ("/trees/a", "a"));
        setup.complete();
        assert_eq!(setup.summary(), None);
        setup.begin("make", "/trees/a/app");
        assert_eq!(setup.summary(), Some(Stage::Completed));
    }

    #[test]
    fn a_command_that_fails_says_what_it_wrote_about_errors() {
        let mut setup = Setup::of(&workspace(json!(null)));
        setup.begin("one", "/a");
        setup.write(Stream::Output, "fine\n");
        assert_eq!(setup.end(Some(0), Duration::from_millis(3)), Ok(()));
        setup.begin("two", "/a");
        setup.write(Stream::Errors, "\u{1b}[31m");
        setup.write(Stream::Output, "no ");
        setup.write(Stream::Errors, "\u{1b}[31mluck\u{1b}[0m\n");
        let why = "Worktree setup command failed: two\nluck";
        assert_eq!(setup.end(Some(2), Duration::ZERO), Err(why.into()));
        assert_eq!(setup.commands[1].log.shown(), ("no luck\n".into(), false));
        setup.fail(why.into());
        assert_eq!(setup.summary(), Some(Stage::Failed));
    }

    #[test]
    fn code_of_somebody_else_waits_until_the_user_allows_it() {
        let source = json!({
            "kind": "change_request", "forge": "github", "number": 4, "headRepository": "some/one",
        });
        let mut workspace = workspace(source);
        let setup = Setup::of(&workspace);
        assert_eq!(setup.summary(), Some(Stage::Blocked));
        let source = setup.blocked_by.unwrap();
        assert_eq!((source.number(), source.head_repository()), (4, "some/one"));
        assert!(workspace.trust() && !workspace.trust());
        assert_eq!(Setup::of(&workspace).stage, Stage::Running);
    }

    #[test]
    fn a_workspace_that_comes_back_hears_what_the_user_decided_meanwhile() {
        let fork = Source::of_pull_request("github", 7, "ann/app").unwrap();
        let checkout = |untrusted: Option<&Source>| Checkout::Git {
            root: "/trees/a".into(),
            branch: None,
            remote: None,
            main_root: None,
            ours: Some(crate::workspaces::Ours {
                base: None,
                untrusted: untrusted.cloned(),
            }),
        };
        let mut away = workspace(serde_json::Value::Null);
        away.project_id = None;
        away.trust();
        let mut beside = away.clone();
        beside.workspace_id = "beside".into();
        away.archived_at = Some("2026-01-02T00:00:00.000Z".into());
        away.distrust(&fork);
        let mut known = Workspaces::default();
        known.workspaces.push(away);
        let hear = |known: &mut Workspaces, untrusted: Option<&Source>| {
            known.hear_of_source(0, &checkout(untrusted));
            known.workspaces[0].untrusted_source()
        };
        // Nothing says that anybody decided.
        assert_eq!(hear(&mut known, None).as_ref(), Some(&fork));
        known.workspaces.push(beside);
        assert_eq!(hear(&mut known, None), None);
        assert_eq!(hear(&mut known, Some(&fork)).as_ref(), Some(&fork));
        known.workspaces[0].trust();
        known.workspaces[1].distrust(&fork);
        assert_eq!(hear(&mut known, None).as_ref(), Some(&fork));
    }
}
