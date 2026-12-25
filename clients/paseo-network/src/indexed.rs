//! Keeps rows in the browser's own database.
//!
//! Every tab of the app shares it. So each directory has a revision, which changes with every write.
//! A tab that missed one must not write over it. Its changes are left out until it has a whole
//! directory again. Chats have no such order, the last one counts.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use js_sys::{Array, Function, Object, Promise, Reflect};
use paseo_client::cache::{Key, Kind, Write};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    IdbCursor, IdbDatabase, IdbFactory, IdbKeyRange, IdbObjectStore, IdbRequest, IdbTransaction,
    IdbTransactionMode,
};

use crate::browser::sleep;
use crate::shelf::{Shelf, Store, StoreError, What};

const NAME: &str = "paseo-kept";
/// The version of the stores themselves. The form of the rows has its own.
const VERSION: u32 = 1;
const ROWS: &str = "rows";
const SIZES: &str = "bytes";
const META: &str = "meta";
const FORM: &str = "form";

pub(crate) struct Indexed {
    name: String,
    database: Option<IdbDatabase>,
    /// The directories as this tab last read or wrote them.
    revisions: BTreeMap<Arc<str>, String>,
}

impl Shelf {
    /// Keeps everything in the browser. If that does not work, nothing is kept, and
    /// [`Shelf::flush`] says why.
    pub fn in_browser(hosts: impl IntoIterator<Item = String>) -> Self {
        let (shelf, keeper) = Self::new(Indexed::new(NAME), hosts);
        spawn_local(keeper.run());
        shelf
    }
}

impl From<JsValue> for StoreError {
    fn from(error: JsValue) -> Self {
        let message = get(&error, "message").and_then(|message| message.as_string());
        Self(message.unwrap_or_else(|| "the browser's database failed".into()))
    }
}

pub(crate) fn get(from: &JsValue, name: &str) -> Option<JsValue> {
    Reflect::get(from, &name.into()).ok()
}

fn text(from: &JsValue, name: &str) -> Option<String> {
    get(from, name)?.as_string()
}

/// Waits for one of two events.
fn either(listen: impl Fn(&Function, &Function)) -> JsFuture {
    let mut listen = |right: Function, wrong: Function| listen(&right, &wrong);
    JsFuture::from(Promise::new(&mut listen))
}

/// The database only waits for the next request while an answer is handled. So between two of them,
/// nothing else may be awaited.
pub(crate) async fn answer(request: &IdbRequest) -> Result<JsValue, StoreError> {
    let answered = either(|right, wrong| {
        request.set_onsuccess(Some(right));
        request.set_onerror(Some(wrong));
    });
    match answered.await {
        Ok(_) => Ok(request.result()?),
        Err(_) => Err(JsValue::from(request.error()?).into()),
    }
}

/// A transaction that goes back unless it is finished.
pub(crate) struct Change {
    transaction: IdbTransaction,
    done: Option<JsFuture>,
}

impl Change {
    pub(crate) fn start(
        database: &IdbDatabase,
        stores: &[&str],
        mode: IdbTransactionMode,
    ) -> Result<Self, StoreError> {
        let stores: Array = stores.iter().map(|name| JsValue::from(*name)).collect();
        let transaction = database.transaction_with_str_sequence_and_mode(&stores, mode)?;
        let done = either(|right, wrong| {
            transaction.set_oncomplete(Some(right));
            transaction.set_onabort(Some(wrong));
        });
        Ok(Self {
            transaction,
            done: Some(done),
        })
    }

    pub(crate) fn store(&self, name: &str) -> Result<IdbObjectStore, StoreError> {
        Ok(self.transaction.object_store(name)?)
    }

    pub(crate) async fn finish(mut self) -> Result<(), StoreError> {
        let done = self.done.take().expect("it finishes once");
        match done.await {
            Ok(_) => Ok(()),
            Err(_) => Err(JsValue::from(self.transaction.error()).into()),
        }
    }
}

impl Drop for Change {
    fn drop(&mut self) {
        if self.done.is_some() {
            // It fails if it went back by itself.
            let _ = self.transaction.abort();
        }
    }
}

fn path(parts: &[&str]) -> Array {
    parts.iter().map(|part| JsValue::from(*part)).collect()
}

fn path_of(key: &Key) -> Array {
    path(&[&key.host, key.kind.name(), &key.id])
}

/// Everything below this. In the order of the database, a list is after every text.
fn below(parts: &[&str]) -> Result<JsValue, StoreError> {
    let end = path(parts);
    end.push(&Array::new());
    Ok(IdbKeyRange::bound(&path(parts), &end)?.into())
}

fn row(id: &str, text: &str, revision: Option<&str>) -> Object {
    let row = Object::new();
    let set = |name: &str, value: JsValue| {
        Reflect::set(&row, &name.into(), &value).expect("it is a plain object");
    };
    set("id", id.into());
    set("text", text.into());
    // In an index, so that all sizes can be read without the rows.
    #[expect(clippy::cast_precision_loss, reason = "no row is that large")]
    set(SIZES, (text.len() as f64).into());
    if let Some(revision) = revision {
        set("revision", revision.into());
    }
    row
}

impl Indexed {
    pub(crate) fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            database: None,
            revisions: BTreeMap::new(),
        }
    }

    fn database(&self) -> Result<&IdbDatabase, StoreError> {
        let closed = || StoreError("the browser's database is not open".into());
        self.database.as_ref().ok_or_else(closed)
    }

    fn saw(&mut self, host: &Arc<str>, revision: Option<String>) {
        match revision {
            Some(revision) => self.revisions.insert(host.clone(), revision),
            None => self.revisions.remove(host),
        };
    }

    /// Finds out which directories can be written, and gives each that is a new revision. Takes out
    /// what does not fit any more.
    async fn admit(
        &self,
        rows: &IdbObjectStore,
        write: &mut Write,
    ) -> Result<BTreeMap<Arc<str>, String>, StoreError> {
        let puts = write.puts.iter().map(|(key, _)| key);
        let own = puts
            .chain(&write.deletes)
            .filter(|key| key.kind != Kind::Chat);
        let mut hosts = write.whole.clone();
        hosts.extend(own.map(|key| key.host.clone()));
        let mut late = BTreeSet::new();
        let mut without_places = BTreeSet::new();
        let mut revisions = BTreeMap::new();
        for host in hosts {
            let new = uuid::Uuid::new_v4().to_string();
            if write.whole.contains(&host) {
                // Another tab may have added rows that this one does not know of.
                for kind in Kind::DIRECTORY {
                    rows.delete(&below(&[&host, kind.name()])?)?;
                }
                revisions.insert(host, new);
                continue;
            }
            let places = path_of(&Key::places(&host));
            let current = answer(&rows.get(&places)?).await?;
            let revision = text(&current, "revision");
            let seen = (self.revisions.get(&host)).filter(|_| !write.drops.contains(&host));
            if revision.as_ref() != seen {
                late.insert(host);
            } else if revision.is_none() {
                without_places.insert(host);
            } else {
                Reflect::set(&current, &"revision".into(), &new.as_str().into())?;
                rows.put_with_key(&current, &places)?;
                revisions.insert(host, new);
            }
        }
        write
            .deletes
            .retain(|key| key.kind == Kind::Chat || !late.contains(&key.host));
        write.puts.retain(|(key, _)| match key.kind {
            Kind::Chat => true,
            Kind::Places => !late.contains(&key.host) && !without_places.contains(&key.host),
            _ => !late.contains(&key.host),
        });
        Ok(revisions)
    }
}

impl Store for Indexed {
    async fn open(&mut self, form: u32) -> Result<Vec<(Key, usize)>, StoreError> {
        // A page that may not keep anything can also have none.
        let factory: IdbFactory = get(&js_sys::global(), "indexedDB")
            .filter(JsValue::is_object)
            .ok_or_else(|| StoreError("the browser has no database".into()))?
            .unchecked_into();
        let request = factory.open_with_u32(&self.name, VERSION)?;
        let new = request.clone();
        let make = Closure::once(move || -> Result<(), JsValue> {
            let database: IdbDatabase = new.result()?.unchecked_into();
            let rows = database.create_object_store(ROWS)?;
            rows.create_index_with_str(SIZES, SIZES)?;
            database.create_object_store(META)?;
            Ok(())
        });
        request.set_onupgradeneeded(Some(make.as_ref().unchecked_ref()));
        let database: IdbDatabase = answer(&request).await?.unchecked_into();

        let change = Change::start(&database, &[ROWS, META], IdbTransactionMode::Readwrite)?;
        let (rows, meta) = (change.store(ROWS)?, change.store(META)?);
        if answer(&meta.get(&FORM.into())?).await? != form {
            rows.clear()?;
            meta.put_with_key(&form.into(), &FORM.into())?;
        }
        let mut index = vec![];
        let request = rows.index(SIZES)?.open_key_cursor()?;
        while let Ok(cursor) = answer(&request).await?.dyn_into::<IdbCursor>() {
            let path: Array = cursor.primary_key()?.unchecked_into();
            let part = |at| path.get(at).as_string();
            let (host, kind, id) = (part(0), part(1), part(2));
            let kind = kind.and_then(|kind| Kind::named(&kind));
            if let (Some(host), Some(kind), Some(id)) = (host, kind, id) {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "it is a length"
                )]
                let bytes = cursor.key()?.as_f64().unwrap_or_default() as usize;
                index.push((Key::new(&host.into(), kind, &id), bytes));
            }
            cursor.continue_()?;
        }
        change.finish().await?;
        self.database = Some(database);
        Ok(index)
    }

    async fn read(
        &mut self,
        host: &Arc<str>,
        what: What<'_>,
    ) -> Result<Vec<(Key, String)>, StoreError> {
        let mode = IdbTransactionMode::Readonly;
        let change = Change::start(self.database()?, &[ROWS], mode)?;
        let rows = change.store(ROWS)?;
        let mut found = vec![];
        let mut revision = None;
        match what {
            What::Directory => {
                for kind in Kind::DIRECTORY {
                    let all = rows.get_all_with_key(&below(&[host, kind.name()])?)?;
                    let all: Array = answer(&all).await?.unchecked_into();
                    for row in all.iter() {
                        if kind == Kind::Places {
                            revision = text(&row, "revision");
                        }
                        let own = text(&row, "id").zip(text(&row, "text"));
                        found.extend(own.map(|(id, text)| (Key::new(host, kind, &id), text)));
                    }
                }
            }
            What::Chat(agent) => {
                let key = Key::new(host, Kind::Chat, agent);
                let row = answer(&rows.get(&path_of(&key))?).await?;
                found.extend(text(&row, "text").map(|text| (key, text)));
            }
        }
        change.finish().await?;
        if matches!(what, What::Directory) {
            self.saw(host, revision);
        }
        Ok(found)
    }

    async fn write(&mut self, write: &mut Write) -> Result<(), StoreError> {
        let mode = IdbTransactionMode::Readwrite;
        let change = Change::start(self.database()?, &[ROWS], mode)?;
        let rows = change.store(ROWS)?;
        for host in &write.drops {
            rows.delete(&below(&[host])?)?;
        }
        let revisions = self.admit(&rows, write).await?;
        for key in &write.deletes {
            rows.delete(&path_of(key))?;
        }
        for (key, text) in &write.puts {
            let revision = revisions
                .get(&key.host)
                .filter(|_| key.kind == Kind::Places);
            let row = row(&key.id, text, revision.map(String::as_str));
            rows.put_with_key(&row, &path_of(key))?;
        }
        change.finish().await?;
        for host in &write.drops {
            self.saw(host, None);
        }
        for (host, revision) in revisions {
            self.saw(&host, Some(revision));
        }
        Ok(())
    }

    fn sleep(&self, time: Duration) -> impl Future<Output = ()> {
        sleep(time)
    }
}
