//! Keeps the bytes of pictures in the browser's own database. Its other storage only has room for
//! texts, and not for many.

use std::collections::{BTreeMap, BTreeSet};

use js_sys::{Array, Uint8Array};
use tokio::sync::oneshot;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{IdbDatabase, IdbFactory, IdbTransactionMode};

use crate::indexed::{Change, answer, get};
use crate::shelf::StoreError;

const NAME: &str = "paseo-attachment-bytes";
const VERSION: u32 = 1;
const BYTES: &str = "attachments";

/// Everything is done in the order in which it was asked for.
#[derive(Debug)]
pub struct Pictures {
    database: IdbDatabase,
    /// Hears why something was not kept.
    failed: fn(&StoreError),
}

impl Pictures {
    /// With all that was kept before, by ID.
    ///
    /// # Errors
    ///
    /// The browser does not let the page keep anything.
    pub async fn open(
        failed: fn(&StoreError),
    ) -> Result<(Self, BTreeMap<String, Vec<u8>>), StoreError> {
        // Whoever waits for this may be woken later than the database waits for the next request.
        let (tell, opened) = oneshot::channel();
        spawn_local(async move {
            // Nobody may want it any more.
            let _ = tell.send(Self::read(failed).await);
        });
        opened
            .await
            .unwrap_or_else(|_| Err(StoreError("the page ended".into())))
    }

    async fn read(
        failed: fn(&StoreError),
    ) -> Result<(Self, BTreeMap<String, Vec<u8>>), StoreError> {
        let factory: IdbFactory = get(&js_sys::global(), "indexedDB")
            .filter(JsValue::is_object)
            .ok_or_else(|| StoreError("the browser has no database".into()))?
            .unchecked_into();
        let request = factory.open_with_u32(NAME, VERSION)?;
        let new = request.clone();
        let make = Closure::once(move || -> Result<(), JsValue> {
            let database: IdbDatabase = new.result()?.unchecked_into();
            database.create_object_store(BYTES)?;
            Ok(())
        });
        request.set_onupgradeneeded(Some(make.as_ref().unchecked_ref()));
        let database: IdbDatabase = answer(&request).await?.unchecked_into();

        let change = Change::start(&database, &[BYTES], IdbTransactionMode::Readonly)?;
        let store = change.store(BYTES)?;
        // Both are in the order of the IDs.
        let ids: Array = answer(&store.get_all_keys()?).await?.unchecked_into();
        let all: Array = answer(&store.get_all()?).await?.unchecked_into();
        change.finish().await?;
        let kept = ids.iter().zip(all.iter()).filter_map(|(id, bytes)| {
            let bytes: Uint8Array = bytes.dyn_into().ok()?;
            Some((id.as_string()?, bytes.to_vec()))
        });
        let kept = kept.collect();
        Ok((Self { database, failed }, kept))
    }

    pub fn write(&self, id: &str, bytes: &[u8]) {
        let start = || {
            let change = self.change()?;
            let store = change.store(BYTES)?;
            store.put_with_key(&Uint8Array::from(bytes), &id.into())?;
            Ok(change)
        };
        self.end(start(), async |change| change.finish().await);
    }

    /// Forgets all others.
    pub fn keep(&self, ids: &BTreeSet<&str>) {
        let ids: BTreeSet<String> = ids.iter().map(|id| (*id).into()).collect();
        self.end(self.change(), async move |change: Change| {
            let store = change.store(BYTES)?;
            let all: Array = answer(&store.get_all_keys()?).await?.unchecked_into();
            for id in all.iter() {
                if !id.as_string().is_some_and(|id| ids.contains(&id)) {
                    store.delete(&id)?;
                }
            }
            change.finish().await
        });
    }

    fn change(&self) -> Result<Change, StoreError> {
        Change::start(&self.database, &[BYTES], IdbTransactionMode::Readwrite)
    }

    fn end(
        &self,
        change: Result<Change, StoreError>,
        rest: impl AsyncFnOnce(Change) -> Result<(), StoreError> + 'static,
    ) {
        let failed = self.failed;
        spawn_local(async move {
            let done = match change {
                Ok(change) => rest(change).await,
                Err(error) => Err(error),
            };
            if let Err(error) = done {
                failed(&error);
            }
        });
    }
}
