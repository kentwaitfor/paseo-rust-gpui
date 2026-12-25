//! Finds out whether nothing goes on in a conversation, so that OpenCode can do without it.

use std::collections::BTreeSet;

use serde_json::Value;

use super::children::{active, session};
use super::talk::Talk;
use super::wire::{Answer, Page, Session, Shell};
use crate::adapters::child::lock;
use crate::providers::ProviderError;

/// `ends_server` tells that OpenCode ends with this conversation, and so does everything in it.
pub async fn rests(talk: &Talk, ends_server: bool) -> Result<bool, ProviderError> {
    let is_used = || {
        let state = lock(&talk.state);
        state.is_over() || state.turn.is_some()
    };
    if is_used() {
        return Ok(false);
    }
    let active = active(talk).await?;
    if ends_server && !active.is_empty() {
        return Ok(false);
    }
    let mut folders = BTreeSet::new();
    let mut family = vec![session(talk, &talk.id).await?];
    let mut seen = BTreeSet::new();
    while let Some(one) = family.pop() {
        if !seen.insert(one.id.clone()) {
            continue;
        }
        let path = format!("/api/session/{}/inbox", one.id);
        let waiting: Answer<Vec<Value>> = talk.api.get(&path, &[]).await?;
        if active.contains_key(&one.id) || !waiting.data.is_empty() {
            return Ok(false);
        }
        family.extend(below(talk, &one.id).await?);
        folders.insert(one.location.directory);
    }
    for folder in &folders {
        let folder = [("location[directory]", folder.as_str())];
        match talk
            .api
            .get::<Answer<Vec<Shell>>>("/api/shell", &folder)
            .await
        {
            Ok(shells) if shells.data.iter().any(|shell| shell.status == "running") => {
                return Ok(false);
            }
            Ok(_) => {}
            Err(error) if error.is_missing_folder() => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(!is_used())
}

/// The helpers that a conversation started itself.
async fn below(talk: &Talk, parent: &str) -> Result<Vec<Session>, ProviderError> {
    let mut all = vec![];
    let mut cursor: Option<String> = None;
    loop {
        let place = match &cursor {
            Some(cursor) => ("cursor", cursor.as_str()),
            None => ("parentID", parent),
        };
        let page: Page<Session> = talk
            .api
            .get("/api/session", &[place, ("limit", "100")])
            .await?;
        all.extend(page.data);
        cursor = page.cursor.next;
        if cursor.is_none() {
            return Ok(all);
        }
    }
}
