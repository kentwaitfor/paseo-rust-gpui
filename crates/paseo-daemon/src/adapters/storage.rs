//! What agents leave on disk, in the files and tables that Paseo uses.

mod conversations;
mod copying;
mod database;
mod moving;
mod receipts;
mod records;
mod subagents;
mod subscriptions;
mod waiting;

use std::path::Path;
use std::sync::Arc;

use anyhow::Context;

use super::uploads::Uploads;
pub use conversations::{Conversation, Conversations};
pub use copying::Moved;
pub use database::Database;
pub use moving::Moving;
pub use receipts::{Receipts, State as ReceiptState, digest};
pub use records::Records;
pub use subagents::Subagents;
pub use subscriptions::Subscriptions;
pub use waiting::{LIMIT as WAITING_LIMIT, Listed, Waiting, WaitingMessage};

pub struct Storage {
    pub records: Records,
    pub conversations: Conversations,
    pub subagents: Subagents,
    pub waiting: Waiting,
    pub subscriptions: Subscriptions,
    pub receipts: Receipts,
    pub uploads: Uploads,
}

impl Storage {
    pub fn open(home: &Path) -> anyhow::Result<Self> {
        let path = home.join("paseo.db");
        let database = Database::open(&path)
            .with_context(|| format!("cannot open the database at {}", path.display()))?;
        Ok(Self::with(Arc::new(database), home))
    }

    fn with(database: Arc<Database>, home: &Path) -> Self {
        Self {
            records: Records::new(home.join("agents")),
            conversations: Conversations::new(Arc::clone(&database)),
            subagents: Subagents::new(Arc::clone(&database)),
            waiting: Waiting::new(Arc::clone(&database)),
            subscriptions: Subscriptions::new(database),
            receipts: Receipts::new(home.join("agent-requests")),
            uploads: Uploads::new(home),
        }
    }
}
