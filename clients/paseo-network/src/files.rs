//! Files that somebody looks at and writes to, for an app.

use std::future::Future;
use std::sync::Arc;

use paseo_client::files::FileRead;
use paseo_client::files::open::{Done, FileId, News, OpenFiles, Trouble, Version};
use paseo_client::time::Moment;
use paseo_client::{Connection, Failure};
use tokio::sync::mpsc::{UnboundedReceiver, WeakUnboundedSender, unbounded_channel};
use tokio::sync::oneshot;

use crate::client::{Client, Order};

/// An open file. Dropping it closes the file, and drops the writes that the daemon does not have yet.
pub struct OpenFile {
    id: FileId,
    orders: WeakUnboundedSender<Order>,
}

/// What happens to an open file.
pub struct FileNews(UnboundedReceiver<News>);

/// Writes to a file wait until this is dropped.
pub struct WritesHeld {
    id: FileId,
    orders: WeakUnboundedSender<Order>,
}

impl Client {
    /// Opens a file of a workspace. It is not asked for before [`OpenFile::look`].
    pub fn open_file(&self, workspace: &str, path: &str) -> (OpenFile, FileNews) {
        let (tell, news) = unbounded_channel();
        let file = OpenFile {
            id: FileId::unique(),
            orders: self.orders.downgrade(),
        };
        let (id, workspace, path) = (file.id, workspace.to_owned(), path.to_owned());
        order(&file.orders, move |files, _, _| {
            files.open(id, &workspace, &path, move |news| {
                let _ = tell.send(news);
            });
        });
        (file, FileNews(news))
    }
}

impl OpenFile {
    /// Whether somebody can see it. Whoever comes back is told what changed meanwhile.
    pub fn look(&self, looks: bool) {
        let id = self.id;
        order(&self.orders, move |files, connection, now| {
            files.look(now, connection, id, looks);
        });
    }

    /// Looks again after a failure.
    pub fn retry(&self) {
        let id = self.id;
        order(&self.orders, move |files, connection, now| {
            files.retry(now, connection, id);
        });
    }

    /// Reads it as text, without the byte order mark. This waits for all earlier writes.
    pub fn read_text(&self) -> impl Future<Output = Result<String, Trouble>> + use<> {
        let id = self.id;
        self.work(move |files, connection, now, done| files.read_text(now, connection, id, done))
    }

    /// Reads it as it is.
    pub fn read_bytes(&self) -> impl Future<Output = Result<FileRead, Trouble>> + use<> {
        let id = self.id;
        self.work(move |files, connection, now, done| files.read_bytes(now, connection, id, done))
    }

    /// Writes it, with a byte order mark if the text had one when it was read. Without `force`,
    /// this only goes over the version that was read or written last.
    pub fn write_text(
        &self,
        text: String,
        force: bool,
    ) -> impl Future<Output = Result<Version, Trouble>> + use<> {
        let id = self.id;
        self.work(move |files, connection, now, done| {
            files.write_text(now, connection, id, &text, force, done);
        })
    }

    /// Like [`Self::write_text`], for a file that is no text.
    pub fn write_bytes(
        &self,
        bytes: Arc<[u8]>,
        force: bool,
    ) -> impl Future<Output = Result<Version, Trouble>> + use<> {
        let id = self.id;
        self.work(move |files, connection, now, done| {
            files.write_bytes(now, connection, id, bytes, force, done);
        })
    }

    /// Lets writes wait, for example while the user is asked whether to discard changes.
    pub fn hold_writes(&self) -> WritesHeld {
        let id = self.id;
        order(&self.orders, move |files, _, _| files.hold(id));
        WritesHeld {
            id,
            orders: self.orders.clone(),
        }
    }

    /// This starts at once, so that work is done in the order of the calls.
    fn work<T, Act>(&self, act: Act) -> impl Future<Output = Result<T, Trouble>> + use<T, Act>
    where
        T: Send + 'static,
        Act: FnOnce(&mut OpenFiles, &mut Connection, Moment, Done<T>) + Send + 'static,
    {
        let (done, outcome) = oneshot::channel();
        order(&self.orders, move |files, connection, now| {
            let done = Box::new(move |result| {
                let _ = done.send(result);
            });
            act(files, connection, now, done);
        });
        // It only goes unanswered if nothing runs the client any more.
        async move { outcome.await.unwrap_or(Err(Failure::Closed.into())) }
    }
}

impl FileNews {
    /// Waits for the next thing that happens. `None` if the file or the client is closed.
    pub async fn next(&mut self) -> Option<News> {
        self.0.recv().await
    }
}

impl Drop for OpenFile {
    fn drop(&mut self) {
        let id = self.id;
        order(&self.orders, move |files, connection, now| {
            files.close(now, connection, id);
        });
    }
}

impl Drop for WritesHeld {
    fn drop(&mut self) {
        let id = self.id;
        order(&self.orders, move |files, connection, now| {
            files.resume(now, connection, id);
        });
    }
}

fn order(
    orders: &WeakUnboundedSender<Order>,
    act: impl FnOnce(&mut OpenFiles, &mut Connection, Moment) + Send + 'static,
) {
    if let Some(orders) = orders.upgrade() {
        let _ = orders.send(Order::WithFiles(Box::new(act)));
    }
}
