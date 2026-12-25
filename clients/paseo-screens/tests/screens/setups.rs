//! The setup of a worktree.

use gpui::{App, Task};
use paseo_screens::{FromSetup, Hear, PreparesWorktrees, Started};

use super::{Asked, listen};

impl PreparesWorktrees for Asked {
    fn observe_setup(&self, workspace: &str, hear: Hear<FromSetup>, cx: &mut App) -> Task<()> {
        self.note(format!("observe {workspace}"));
        listen(&self.setups, workspace.into(), hear, cx)
    }

    fn run_setup(&self, workspace: &str) -> Started {
        self.note(format!("run {workspace}"));
        let refused = self.refuses.borrow().clone();
        Box::pin(async move { refused.map_or(Ok(()), Err) })
    }
}
