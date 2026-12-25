//! Keeps chats and directories where the app finds them the next time it starts.
//!
//! One task has the store to itself, for all daemons. It gathers what changes and writes it all
//! together. What to write and what has to go is decided in [`paseo_client::cache`].

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use paseo_client::cache::{
    Cache, Content, DirectoryNews, FORM, KeptDirectory, Key, Kind, LIMIT, Write,
};
use paseo_client::chat::KeptChat;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use web_time::Instant;

/// How long a change waits for others.
const GATHER: Duration = Duration::from_secs(1);

/// Why the store does not work. The app does not need it, so this is only for the log.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct StoreError(pub(crate) String);

/// Keeps rows of text. A target has one.
pub(crate) trait Store {
    /// The size of each row. Rows of another form are gone before that.
    fn open(&mut self, form: u32) -> impl Future<Output = Result<Vec<(Key, usize)>, StoreError>>;
    /// The rows of one daemon.
    fn read(
        &mut self,
        host: &Arc<str>,
        what: What<'_>,
    ) -> impl Future<Output = Result<Vec<(Key, String)>, StoreError>>;
    /// All of it or nothing. If somebody else changed the store meanwhile, it can take out what does
    /// not fit any more.
    fn write(&mut self, write: &mut Write) -> impl Future<Output = Result<(), StoreError>>;
    fn sleep(&self, time: Duration) -> impl Future<Output = ()>;
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum What<'a> {
    Directory,
    Chat(&'a str),
}

/// Where chats and directories are kept, for all daemons of the app. Copies share it.
#[derive(Debug, Clone)]
pub struct Shelf {
    orders: UnboundedSender<Order>,
}

/// The place of one daemon on the [`Shelf`].
#[derive(Debug, Clone)]
pub struct Kept {
    /// The ID that the daemon has to have.
    pub(crate) host: Arc<str>,
    orders: UnboundedSender<Order>,
}

#[derive(Debug)]
enum Order {
    SetHosts(BTreeSet<Arc<str>>),
    Directory(Arc<str>, DirectoryNews),
    Chats(Arc<str>, Vec<(String, Content)>),
    ReadDirectory(Arc<str>, Asker),
    ReadChat(Arc<str>, String, Asker),
    Flush(oneshot::Sender<Result<(), StoreError>>),
}

/// What the store had. Nothing is an answer too.
#[derive(Debug)]
pub(crate) enum Answer {
    Directory(KeptDirectory),
    Chat(String, Option<KeptChat>),
}

/// Gets exactly one answer, whatever happens to the store.
#[derive(Debug)]
struct Asker {
    to: UnboundedSender<Answer>,
    nothing: Option<Answer>,
}

impl Asker {
    fn new(to: &UnboundedSender<Answer>, nothing: Answer) -> Self {
        Self {
            to: to.clone(),
            nothing: Some(nothing),
        }
    }

    fn answer(mut self, answer: Answer) {
        self.nothing = Some(answer);
    }
}

impl Drop for Asker {
    fn drop(&mut self) {
        if let Some(answer) = self.nothing.take() {
            let _ = self.to.send(answer);
        }
    }
}

impl Shelf {
    /// The caller has to run the keeper.
    pub(crate) fn new<S: Store>(
        store: S,
        hosts: impl IntoIterator<Item = String>,
    ) -> (Self, Keeper<S>) {
        let (sender, orders) = unbounded_channel();
        let shelf = Self { orders: sender };
        shelf.set_hosts(hosts);
        let keeper = Keeper {
            store,
            cache: Cache::new(LIMIT, []),
            orders,
            last: Ok(()),
        };
        (shelf, keeper)
    }

    /// The daemons that the app knows. What is kept of any other goes.
    pub fn set_hosts(&self, hosts: impl IntoIterator<Item = String>) {
        let hosts = hosts.into_iter().map(Arc::from).collect();
        let _ = self.orders.send(Order::SetHosts(hosts));
    }

    /// The place of a daemon. Nothing is kept there unless the app knows it.
    #[must_use]
    pub fn of(&self, server_id: &str) -> Kept {
        Kept {
            host: server_id.into(),
            orders: self.orders.clone(),
        }
    }

    /// Writes everything now. Call this when the app goes to the background, because it may never
    /// come back.
    pub async fn flush(&self) -> Result<(), StoreError> {
        let (done, flushed) = oneshot::channel();
        let _ = self.orders.send(Order::Flush(done));
        let gone = || Err(StoreError("the store has stopped".into()));
        flushed.await.unwrap_or_else(|_| gone())
    }
}

impl Kept {
    pub(crate) fn read_directory(&self, to: &UnboundedSender<Answer>) {
        let asker = Asker::new(to, Answer::Directory(KeptDirectory::default()));
        let _ = self
            .orders
            .send(Order::ReadDirectory(self.host.clone(), asker));
    }

    pub(crate) fn read_chat(&self, agent: String, to: &UnboundedSender<Answer>) {
        let asker = Asker::new(to, Answer::Chat(agent.clone(), None));
        let _ = self
            .orders
            .send(Order::ReadChat(self.host.clone(), agent, asker));
    }

    pub(crate) fn put_directory(&self, news: DirectoryNews) {
        let _ = self.orders.send(Order::Directory(self.host.clone(), news));
    }

    pub(crate) fn put_chats(&self, chats: Vec<(String, Content)>) {
        if !chats.is_empty() {
            let _ = self.orders.send(Order::Chats(self.host.clone(), chats));
        }
    }
}

/// Has the store to itself.
pub(crate) struct Keeper<S> {
    store: S,
    cache: Cache,
    orders: UnboundedReceiver<Order>,
    /// How the last write went.
    last: Result<(), StoreError>,
}

impl<S: Store> Keeper<S> {
    /// Runs until the last copy of the shelf is gone, and writes what is left.
    pub async fn run(mut self) {
        match self.store.open(FORM).await {
            Ok(index) => self.cache = Cache::new(LIMIT, index),
            Err(error) => return self.refuse(&error).await,
        }
        let mut due = None;
        loop {
            // Changes that keep coming do not put it off, because the time starts with the first.
            due =
                (self.cache.has_waiting()).then(|| due.unwrap_or_else(|| Instant::now() + GATHER));
            let gathered = async {
                match due {
                    Some(due) => {
                        let wait = due.saturating_duration_since(Instant::now());
                        self.store.sleep(wait).await;
                    }
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                biased;
                () = gathered => {
                    self.write().await;
                    due = None;
                }
                order = self.orders.recv() => match order {
                    Some(order) => self.obey(order).await,
                    None => break,
                },
            }
        }
        self.write().await;
    }

    /// Without a store there is nothing to find.
    async fn refuse(&mut self, error: &StoreError) {
        while let Some(order) = self.orders.recv().await {
            if let Order::Flush(done) = order {
                let _ = done.send(Err(error.clone()));
            }
        }
    }

    async fn obey(&mut self, order: Order) {
        match order {
            Order::ReadDirectory(host, asker) => {
                let Some(rows) = self.read(&host, What::Directory).await else {
                    return;
                };
                let (kept, broken) = KeptDirectory::read(&rows);
                self.cache.mend(&host, &kept, broken);
                asker.answer(Answer::Directory(kept));
            }
            Order::ReadChat(host, agent, asker) => {
                let rows = self.read(&host, What::Chat(&agent)).await;
                let Some((key, text)) = rows.and_then(|rows| rows.into_iter().next()) else {
                    return;
                };
                let kept = KeptChat::read(&agent, &text);
                if kept.is_none() {
                    self.cache.delete(key);
                }
                asker.answer(Answer::Chat(agent, kept));
            }
            Order::Flush(done) => {
                self.write().await;
                let _ = done.send(self.last.clone());
            }
            Order::SetHosts(hosts) => self.cache.set_hosts(hosts),
            Order::Directory(host, news) => self.cache.follow(&host, news),
            Order::Chats(host, chats) => {
                for (agent, content) in chats {
                    self.cache.put(Key::new(&host, Kind::Chat, &agent), content);
                }
            }
        }
    }

    /// `None` if the store fails, or does not have the newest.
    async fn read(&mut self, host: &Arc<str>, what: What<'_>) -> Option<Vec<(Key, String)>> {
        if self.cache.has_waiting_of(host) {
            self.write().await;
            if self.cache.has_waiting_of(host) {
                return None;
            }
        }
        self.store.read(host, what).await.ok()
    }

    async fn write(&mut self) {
        let mut write = self.cache.next_write();
        self.last = if write.is_empty() {
            Ok(())
        } else {
            self.store.write(&mut write).await
        };
        match self.last {
            Ok(()) => self.cache.written(write),
            Err(_) => self.cache.failed(write),
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;

    /// A file of its own, which goes with this.
    struct File(PathBuf);

    impl File {
        fn new() -> Self {
            let name = format!("paseo-shelf-{}.db", uuid::Uuid::new_v4());
            Self(std::env::temp_dir().join(name))
        }

        fn shelf(&self) -> Shelf {
            Shelf::in_file(&self.0, ["a".to_owned(), "b".to_owned()]).unwrap()
        }

        fn change(&self, sql: &str) {
            let file = rusqlite::Connection::open(&self.0).unwrap();
            assert!(file.execute(sql, []).unwrap() > 0);
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            for end in ["", "-wal", "-shm"] {
                let mut path = self.0.clone().into_os_string();
                path.push(end);
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn project(id: &str) -> (Kind, String, Content) {
        let project = json!({
            "projectId": id, "projectDisplayName": id, "projectRootPath": "/p",
            "projectKind": "git",
        });
        let project = serde_json::from_value(project).unwrap();
        (
            Kind::Project,
            id.into(),
            Content::Project(Arc::new(project)),
        )
    }

    fn projects(ids: &[&str]) -> DirectoryNews {
        DirectoryNews {
            puts: ids.iter().map(|id| project(id)).collect(),
            ..DirectoryNews::default()
        }
    }

    fn chat() -> Content {
        Content::Chat {
            open: Arc::default(),
            unsettled: None,
        }
    }

    async fn directory(kept: &Kept) -> KeptDirectory {
        let (to, mut answers) = unbounded_channel();
        kept.read_directory(&to);
        match answers.recv().await.unwrap() {
            Answer::Directory(kept) => kept,
            Answer::Chat(..) => panic!("a chat"),
        }
    }

    async fn has_chat(kept: &Kept, agent: &str) -> bool {
        let (to, mut answers) = unbounded_channel();
        kept.read_chat(agent.into(), &to);
        match answers.recv().await.unwrap() {
            Answer::Chat(of, chat) if of == agent => chat.is_some(),
            other => panic!("{other:?}"),
        }
    }

    /// What a directory with only these projects reads as.
    async fn only(ids: &[&str]) -> KeptDirectory {
        let file = File::new();
        let kept = file.shelf().of("a");
        kept.put_directory(projects(ids));
        directory(&kept).await
    }

    #[tokio::test]
    async fn it_is_there_the_next_time() {
        let file = File::new();
        let shelf = file.shelf();
        let own = shelf.of("a");
        own.put_directory(projects(&["one", "two"]));
        own.put_chats(vec![("x".into(), chat())]);
        shelf.of("unknown").put_directory(projects(&["one"]));
        // Whoever reads gets the newest.
        assert_eq!(directory(&own).await, only(&["one", "two"]).await);
        shelf.flush().await.unwrap();

        let shelf = file.shelf();
        assert_eq!(directory(&shelf.of("a")).await, only(&["one", "two"]).await);
        assert!(has_chat(&shelf.of("a"), "x").await);
        assert!(!has_chat(&shelf.of("a"), "y").await);
        for host in ["b", "unknown"] {
            assert_eq!(directory(&shelf.of(host)).await, KeptDirectory::default());
        }
    }

    #[tokio::test]
    async fn only_the_user_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let file = File::new();
        file.shelf().flush().await.unwrap();
        let mode = std::fs::metadata(&file.0).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[tokio::test]
    async fn rows_of_another_form_go() {
        let file = File::new();
        let shelf = file.shelf();
        shelf.of("a").put_directory(projects(&["one"]));
        shelf.flush().await.unwrap();
        file.change("UPDATE meta SET value = '0'");
        let kept = file.shelf().of("a");
        assert_eq!(directory(&kept).await, KeptDirectory::default());
    }

    #[tokio::test]
    async fn a_row_that_does_not_read_goes_alone() {
        let file = File::new();
        let shelf = file.shelf();
        let kept = shelf.of("a");
        kept.put_directory(projects(&["one", "two"]));
        kept.put_chats(vec![("x".into(), chat())]);
        shelf.flush().await.unwrap();
        file.change("UPDATE rows SET text = '{' WHERE id IN ('one', 'x')");
        assert_eq!(directory(&kept).await, only(&["two"]).await);
        assert!(!has_chat(&kept, "x").await);
        shelf.flush().await.unwrap();
        file.change("DELETE FROM rows WHERE id = 'two'");
        let file = rusqlite::Connection::open(&file.0).unwrap();
        let sql = "SELECT count(*) FROM rows WHERE kind <> 'places'";
        let left: i64 = file.query_row(sql, [], |row| row.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[tokio::test]
    async fn without_a_file_there_is_just_nothing() {
        let shelf = Shelf::in_file("/nowhere/kept.db", ["a".to_owned()]).unwrap();
        let kept = shelf.of("a");
        kept.put_directory(projects(&["one"]));
        assert_eq!(directory(&kept).await, KeptDirectory::default());
        assert!(!has_chat(&kept, "x").await);
        shelf.flush().await.unwrap_err();
    }

    /// A store that says how often it was written, and that can fail.
    #[derive(Clone, Default)]
    struct Played(Arc<Mutex<Play>>);

    #[derive(Default)]
    struct Play {
        fails: bool,
        /// How many rows each write had.
        writes: Vec<usize>,
    }

    impl Store for Played {
        async fn open(&mut self, _: u32) -> Result<Vec<(Key, usize)>, StoreError> {
            Ok(vec![])
        }

        async fn read(
            &mut self,
            _: &Arc<str>,
            _: What<'_>,
        ) -> Result<Vec<(Key, String)>, StoreError> {
            Ok(vec![])
        }

        async fn write(&mut self, write: &mut Write) -> Result<(), StoreError> {
            let mut play = self.0.lock().unwrap();
            play.writes.push(write.puts.len());
            if play.fails {
                return Err(StoreError("full".into()));
            }
            Ok(())
        }

        async fn sleep(&self, time: Duration) {
            tokio::time::sleep(time).await;
        }
    }

    #[tokio::test]
    async fn changes_are_written_together_and_again_after_a_failure() {
        let store = Played::default();
        let (shelf, keeper) = Shelf::new(store.clone(), ["a".to_owned()]);
        let keeper = tokio::spawn(keeper.run());
        let kept = shelf.of("a");
        store.0.lock().unwrap().fails = true;
        for id in ["one", "two", "three"] {
            kept.put_directory(projects(&[id]));
        }
        assert_eq!(shelf.flush().await, Err(StoreError("full".into())));
        store.0.lock().unwrap().fails = false;
        // It tries again by itself, after its usual time.
        tokio::time::sleep(GATHER * 2).await;
        assert_eq!(store.0.lock().unwrap().writes, [3, 3]);

        // What is left is written at the end.
        kept.put_directory(projects(&["four"]));
        drop((kept, shelf));
        keeper.await.unwrap();
        assert_eq!(store.0.lock().unwrap().writes, [3, 3, 1]);
    }
}
