//! What `clients/compare/kept-in-browser.mjs` runs in real browsers. Cargo has no tests there.

#[cfg(not(target_family = "wasm"))]
fn main() {
    println!("This is for browsers, see clients/compare/kept-in-browser.mjs");
}

#[cfg(target_family = "wasm")]
fn main() {}

// The store and what is around it are the crate's own business, so they are built once more here.
#[cfg(target_family = "wasm")]
#[path = "../src/browser.rs"]
#[expect(dead_code, reason = "only its clock is used")]
mod browser;
#[cfg(target_family = "wasm")]
#[path = "../src/indexed.rs"]
#[expect(dead_code, reason = "each test has a database of its own")]
mod indexed;
#[cfg(target_family = "wasm")]
#[path = "../src/network.rs"]
#[expect(dead_code, reason = "the browser's sockets need it")]
mod network;
#[cfg(target_family = "wasm")]
#[path = "../src/shelf.rs"]
#[expect(dead_code, reason = "the client uses the rest")]
mod shelf;

#[cfg(target_family = "wasm")]
mod page {
    use std::collections::{BTreeMap, BTreeSet};
    use std::future::poll_fn;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Wake, Waker};
    use std::time::Duration;

    use paseo_client::Settings;
    use paseo_client::cache::{Cache, Content, DirectoryNews, FORM, Key, Kind, LIMIT};
    use paseo_client::chat::Content as Said;
    use paseo_client::directory::Places;
    use paseo_client::hello::{ClientId, Introduction};
    use paseo_network::{Client, Pictures, Shelf};
    use paseo_protocol::WSClientType;
    use serde_json::json;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::spawn_local;

    use crate::browser::sleep;
    use crate::indexed::Indexed;
    use crate::shelf::{Store, What};

    /// One tab of the app.
    struct Tab {
        store: Indexed,
        cache: Cache,
        host: Arc<str>,
    }

    impl Tab {
        async fn open(name: &str, form: u32) -> Self {
            let mut store = Indexed::new(name);
            let index = store.open(form).await.unwrap();
            let mut cache = Cache::new(LIMIT, index);
            let host: Arc<str> = "a".into();
            cache.set_hosts(BTreeSet::from([host.clone()]));
            Self { store, cache, host }
        }

        async fn write(&mut self) {
            let mut write = self.cache.next_write();
            self.store.write(&mut write).await.unwrap();
            self.cache.written(write);
        }

        async fn put(&mut self, is_whole: bool, projects: &[&str]) {
            let mut puts: Vec<_> = projects.iter().map(|id| project(id)).collect();
            puts.push((
                Kind::Places,
                String::new(),
                Content::Places(Places::default()),
            ));
            let news = DirectoryNews {
                is_whole,
                puts,
                ..DirectoryNews::default()
            };
            self.cache.follow(&self.host, news);
            self.write().await;
        }

        /// The projects, and whether there are places.
        async fn read(&mut self) -> String {
            let rows = self.store.read(&self.host, What::Directory).await.unwrap();
            let names = rows.iter().map(|(key, _)| match key.kind {
                Kind::Places => "+",
                _ => key.id.as_str(),
            });
            names.collect::<Vec<_>>().join(" ")
        }

        async fn has_chat(&mut self, agent: &str) -> bool {
            let rows = self.store.read(&self.host, What::Chat(agent)).await;
            !rows.unwrap().is_empty()
        }
    }

    fn project(id: &str) -> (Kind, String, Content) {
        let project = json!({
            "projectId": id, "projectDisplayName": "ü", "projectRootPath": "/p",
            "projectKind": "git",
        });
        let project = serde_json::from_value(project).unwrap();
        (
            Kind::Project,
            id.into(),
            Content::Project(Arc::new(project)),
        )
    }

    fn chat() -> Content {
        Content::Chat {
            open: Arc::default(),
            unsettled: None,
        }
    }

    #[wasm_bindgen]
    pub async fn rows_stay(name: String) {
        let mut tab = Tab::open(&name, FORM).await;
        assert_eq!(tab.read().await, "");
        tab.put(true, &["one", "two"]).await;
        tab.cache.put(Key::new(&tab.host, Kind::Chat, "x"), chat());
        tab.write().await;

        // The sizes are those that were written, so the limit holds.
        let mut again = Indexed::new(&name);
        let mut index = again.open(FORM).await.unwrap();
        index.sort();
        let mut sizes = vec![];
        let host = &tab.host;
        for what in [What::Directory, What::Chat("x")] {
            let rows = again.read(host, what).await.unwrap();
            sizes.extend(rows.into_iter().map(|(key, text)| (key, text.len())));
        }
        sizes.sort();
        assert_eq!(index, sizes);
        assert_eq!(index.len(), 4);

        let mut again = Tab::open(&name, FORM).await;
        assert_eq!(again.read().await, "one two +");
        assert!(again.has_chat("x").await && !again.has_chat("y").await);
        again
            .cache
            .delete(Key::new(&again.host, Kind::Project, "one"));
        again.write().await;
        assert_eq!(again.read().await, "two +");

        // A daemon that is gone takes all of it along.
        again.cache.set_hosts(BTreeSet::new());
        again.write().await;
        assert_eq!(again.read().await, "");
        assert!(!again.has_chat("x").await);
    }

    #[wasm_bindgen]
    pub async fn rows_of_another_form_go(name: String) {
        Tab::open(&name, FORM).await.put(true, &["one"]).await;
        let mut newer = Tab::open(&name, FORM + 1).await;
        assert_eq!(newer.read().await, "");
    }

    #[wasm_bindgen]
    pub async fn a_late_tab_does_not_write_over_another(name: String) {
        let mut first = Tab::open(&name, FORM).await;
        first.put(true, &["one"]).await;
        let mut second = Tab::open(&name, FORM).await;
        assert_eq!(second.read().await, "one +");

        // The first goes on, and the second missed it.
        first.put(false, &["two"]).await;
        second.put(false, &["late"]).await;
        assert_eq!(first.read().await, "one two +");
        // Its chats still count.
        second
            .cache
            .put(Key::new(&second.host, Kind::Chat, "x"), chat());
        second.write().await;
        assert!(first.has_chat("x").await);

        // A whole directory takes the place of all of it, and now the first is late.
        second.put(true, &["three"]).await;
        first.put(false, &["late"]).await;
        assert_eq!(second.read().await, "three +");
        second.put(false, &["four"]).await;
        assert_eq!(second.read().await, "four three +");

        // Whoever reads it again can go on from there.
        assert_eq!(first.read().await, "four three +");
        first.put(false, &["five"]).await;
        assert_eq!(first.read().await, "five four three +");
    }

    #[wasm_bindgen]
    pub async fn places_need_a_whole_directory(name: String) {
        let mut tab = Tab::open(&name, FORM).await;
        tab.put(false, &["one"]).await;
        assert_eq!(tab.read().await, "one");
    }

    struct Later(Waker);

    impl Wake for Later {
        fn wake(self: Arc<Self>) {
            spawn_local(async move {
                sleep(Duration::ZERO).await;
                self.0.wake_by_ref();
            });
        }
    }

    /// Goes on as late as GPUI does, after what the browser has to do until then.
    async fn as_in_the_app<T>(what: impl Future<Output = T>) -> T {
        let mut what = pin!(what);
        poll_fn(|cx| {
            let later = Waker::from(Arc::new(Later(cx.waker().clone())));
            what.as_mut().poll(&mut Context::from_waker(&later))
        })
        .await
    }

    /// They are in a database of their own, so the name is not needed.
    #[wasm_bindgen]
    pub async fn wanted_pictures_stay(_name: String) {
        let failed = |error: &_| panic!("{error}");
        let (pictures, kept) = Pictures::open(failed).await.unwrap();
        assert_eq!(kept, BTreeMap::new());
        pictures.write("att_1", &[0, 255]);
        pictures.write("att_2", &[2]);
        pictures.keep(&BTreeSet::from(["att_2"]));
        pictures.write("att_3", &[]);

        // It comes after all that was asked for before.
        let (_, kept) = as_in_the_app(Pictures::open(failed)).await.unwrap();
        let wanted = [("att_2".into(), vec![2]), ("att_3".into(), vec![])];
        assert_eq!(kept, wanted.into());
    }

    fn settings(address: &str) -> Settings {
        let introduction =
            Introduction::new(ClientId::new("browser").unwrap(), WSClientType::Browser);
        let mut ids = 0;
        let new_id = move || {
            ids += 1;
            format!("{ids}")
        };
        Settings::new(address.parse().unwrap(), introduction, new_id)
    }

    /// Shows the only chat of the daemon, until it has this many prompts and replies. Without
    /// `connects`, only what was kept can be there.
    #[wasm_bindgen]
    pub async fn shows_the_chat(address: String, agent: String, rows: usize, connects: bool) {
        let shelf = Shelf::in_browser(["srv_parity".to_owned()]);
        let client = Client::start_kept(settings(&address), shelf.of("srv_parity"));
        let mut chats = client.chats();
        let viewer = client.viewer();
        viewer.show([agent.clone()]);
        if connects {
            client.connect().await.unwrap();
        }
        loop {
            let shown = chats.shown();
            let open = shown.get(&agent).and_then(|chat| chat.open.as_deref());
            let there = open.map_or(0, |open| {
                let rows = open.chat.rows.settled.iter().chain(&open.chat.rows.live);
                rows.filter(|row| matches!(row.content, Said::Prompt(_) | Said::Reply(_)))
                    .count()
            });
            if there == rows && (!connects || open.is_some_and(|open| open.is_synced)) {
                break;
            }
            chats.changed().await.expect("an open client");
        }
        shelf.flush().await.unwrap();
    }

    /// Without a database, everything works but nothing is kept.
    #[wasm_bindgen]
    pub async fn says_why_nothing_is_kept() -> String {
        let shelf = Shelf::in_browser(["a".to_owned()]);
        shelf.flush().await.unwrap_err().to_string()
    }
}
