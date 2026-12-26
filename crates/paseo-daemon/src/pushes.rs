//! Tells phones what their user should know while they look at no client.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use futures_util::future::join_all;
use jiff::Timestamp;
use paseo_core::pushes::{Kind, Message, Phones};
use serde_json::Value;

use crate::adapters::phones::{PhoneFile, PushService};

pub struct Pushes {
    phones: Mutex<Phones>,
    file: PhoneFile,
    service: PushService,
}

impl Pushes {
    /// A file that cannot be read does not stop the daemon. The phones say again where they are.
    pub fn load(home: &Path, service: PushService) -> Self {
        let file = PhoneFile::new(home);
        let phones = file.load(now()).unwrap_or_else(|error| {
            tracing::warn!(%error, "the phones that get messages could not be read");
            Phones::default()
        });
        Self {
            phones: Mutex::new(phones),
            file,
            service,
        }
    }

    /// Notes that a phone is still there, and what its user wants to hear if it says so.
    pub fn renew(&self, token: &str, preferences: Option<&Value>) -> anyhow::Result<()> {
        self.change(|phones| phones.renewed(token, preferences, now()))
    }

    /// Sends no more messages to a phone.
    pub fn forget(&self, token: &str) -> anyhow::Result<()> {
        self.change(|phones| phones.without(token))
    }

    /// Changes nothing if it cannot be saved.
    fn change(&self, change: impl FnOnce(&Phones) -> Option<Phones>) -> anyhow::Result<()> {
        // Phones are only replaced as a whole, so they are whole after a panic.
        let mut phones = self.phones.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(changed) = change(&phones) {
            self.file.save(&changed).inspect_err(|error| {
                tracing::warn!(%error, "the phones that get messages were not saved");
            })?;
            *phones = changed;
        }
        Ok(())
    }

    pub async fn send(&self, message: &Message, kind: Kind) {
        let addressed = self.addressed(message, kind);
        let count: usize = addressed.iter().map(|(tokens, _)| tokens.len()).sum();
        tracing::info!(count, ?kind, "sending a message to phones");
        let sent = addressed.iter();
        let sent = sent.map(|(tokens, message)| self.service.send(tokens, message));
        for gone in join_all(sent).await.into_iter().flatten() {
            let _ = self.forget(&gone);
        }
    }

    fn addressed(&self, message: &Message, kind: Kind) -> Vec<(Vec<String>, Message)> {
        let now = now();
        // Those that were not heard of for long get nothing, also if that cannot be saved.
        let _ = self.change(|phones| phones.active(now));
        let phones = self.phones.lock().unwrap_or_else(PoisonError::into_inner);
        let active = phones.active(now);
        active.as_ref().unwrap_or(&phones).addressed(message, kind)
    }
}

fn now() -> i64 {
    Timestamp::now().as_millisecond()
}
