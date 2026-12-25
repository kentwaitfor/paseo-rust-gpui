//! Keeps rows in a SQLite file, on Mac, Linux and iOS.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use paseo_client::cache::{Key, Kind, Write};
use rusqlite::{Connection, Error, OptionalExtension, params};

use crate::shelf::{Shelf, Store, StoreError, What};

const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS rows (
        host TEXT NOT NULL,
        kind TEXT NOT NULL,
        id TEXT NOT NULL,
        text TEXT NOT NULL,
        PRIMARY KEY (host, kind, id)
    );
";

struct Sqlite {
    path: PathBuf,
    file: Option<Connection>,
}

impl From<Error> for StoreError {
    fn from(error: Error) -> Self {
        Self(error.to_string())
    }
}

impl Shelf {
    /// Keeps everything in this file, on a thread of its own. The folder has to be there. If the
    /// file does not work, nothing is kept, and [`Shelf::flush`] says why.
    ///
    /// The thread ends after the last copy of the shelf and the last client on it are gone.
    pub fn in_file(
        path: impl Into<PathBuf>,
        hosts: impl IntoIterator<Item = String>,
    ) -> std::io::Result<Self> {
        let store = Sqlite {
            path: path.into(),
            file: None,
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?;
        let (shelf, keeper) = Self::new(store, hosts);
        std::thread::Builder::new()
            .name("paseo-shelf".into())
            .spawn(move || runtime.block_on(keeper.run()))?;
        Ok(shelf)
    }
}

impl Sqlite {
    fn file(&mut self) -> Result<&mut Connection, StoreError> {
        let closed = || StoreError("the file is not open".into());
        self.file.as_mut().ok_or_else(closed)
    }
}

impl Store for Sqlite {
    async fn open(&mut self, form: u32) -> Result<Vec<(Key, usize)>, StoreError> {
        let private = private_file(&self.path);
        private.map_err(|error| StoreError(error.to_string()))?;
        let mut file = Connection::open(&self.path)?;
        let index = prepare(&mut file, form)?;
        self.file = Some(file);
        Ok(index)
    }

    async fn read(
        &mut self,
        host: &Arc<str>,
        what: What<'_>,
    ) -> Result<Vec<(Key, String)>, StoreError> {
        let file = self.file()?;
        let mut rows = vec![];
        match what {
            What::Directory => {
                let sql = "SELECT id, text FROM rows WHERE host = ?1 AND kind = ?2";
                let mut query = file.prepare_cached(sql)?;
                for kind in Kind::DIRECTORY {
                    let found = query.query_map(params![host, kind.name()], |row| {
                        let id: String = row.get(0)?;
                        Ok((Key::new(host, kind, &id), row.get(1)?))
                    })?;
                    rows.extend(found.collect::<Result<Vec<_>, _>>()?);
                }
            }
            What::Chat(agent) => {
                let sql = "SELECT text FROM rows WHERE host = ?1 AND kind = ?2 AND id = ?3";
                let mut query = file.prepare_cached(sql)?;
                let key = params![host, Kind::Chat.name(), agent];
                let text = query.query_row(key, |row| row.get(0)).optional()?;
                rows.extend(text.map(|text| (Key::new(host, Kind::Chat, agent), text)));
            }
        }
        Ok(rows)
    }

    async fn write(&mut self, write: &mut Write) -> Result<(), StoreError> {
        // Without a commit it all goes back.
        let change = self.file()?.transaction()?;
        {
            let mut drop = change.prepare_cached("DELETE FROM rows WHERE host = ?1")?;
            for host in &write.drops {
                drop.execute([host])?;
            }
            let sql = "DELETE FROM rows WHERE host = ?1 AND kind = ?2 AND id = ?3";
            let mut delete = change.prepare_cached(sql)?;
            for key in &write.deletes {
                delete.execute(params![key.host, key.kind.name(), key.id])?;
            }
            let sql = "INSERT OR REPLACE INTO rows (host, kind, id, text) VALUES (?1, ?2, ?3, ?4)";
            let mut put = change.prepare_cached(sql)?;
            for (key, text) in &write.puts {
                put.execute(params![key.host, key.kind.name(), key.id, text])?;
            }
        }
        Ok(change.commit()?)
    }

    async fn sleep(&self, time: Duration) {
        tokio::time::sleep(time).await;
    }
}

/// Makes the tables, throws away rows of another form, and gives the size of every other one.
fn prepare(file: &mut Connection, form: u32) -> Result<Vec<(Key, usize)>, Error> {
    file.busy_timeout(Duration::from_secs(5))?;
    file.pragma_update(None, "journal_mode", "WAL")?;
    let change = file.transaction()?;
    change.execute_batch(TABLES)?;
    let sql = "SELECT value FROM meta WHERE key = 'form'";
    let own: Option<String> = change.query_row(sql, [], |row| row.get(0)).optional()?;
    if own != Some(form.to_string()) {
        change.execute("DELETE FROM rows", [])?;
        let sql = "INSERT OR REPLACE INTO meta (key, value) VALUES ('form', ?1)";
        change.execute(sql, [form.to_string()])?;
    }
    change.commit()?;
    let sql = "SELECT host, kind, id, length(CAST(text AS BLOB)) FROM rows";
    let mut query = file.prepare(sql)?;
    let rows = query.query_map([], |row| {
        let (host, kind, id): (Arc<str>, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let kind = Kind::named(&kind);
        Ok(kind.map(|kind| (Key { host, kind, id }, row.get::<_, usize>(3))))
    })?;
    let mut index = vec![];
    for row in rows {
        if let Some((key, size)) = row? {
            index.push((key, size?));
        }
    }
    Ok(index)
}

/// Chats are nobody else's to read. SQLite gives its side files the same mode.
fn private_file(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut options = std::fs::OpenOptions::new();
    let file = options.append(true).create(true).mode(0o600).open(path)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))
}
