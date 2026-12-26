//! What was written but not sent, for all windows of the app.
//!
//! With one of its own, each window would write over what the others keep, and take away their
//! pictures. The tabs of a browser can't share it, so what they keep is joined.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EntityId, EventEmitter, Global, Task, WeakEntity, Window};
use jiff::Timestamp;
use paseo_attachments::Item;
use paseo_composer::{Drafts, For};
use paseo_ui::storage::storage;

use crate::icons;
use crate::screens::Screens;

/// So long after the last key, what is written is kept.
const REST: Duration = Duration::from_millis(200);

pub(crate) struct Unsent {
    drafts: Drafts,
    /// The pictures of the drafts whose bytes are kept, by ID.
    pictures: BTreeSet<String>,
    /// What is not kept yet, by the keys of the drafts, with the window that wrote it.
    news: Written,
    /// Runs as long as there are news.
    save: Option<Task<()>>,
}

/// By the keys of drafts, the window that wrote each. `None` if it was another tab of the browser.
type Written = BTreeMap<String, Option<EntityId>>;

/// These drafts are not as they were.
pub(crate) struct Saved(Written);

impl EventEmitter<Saved> for Unsent {}

fn since_1970() -> Duration {
    Timestamp::now().as_duration().unsigned_abs()
}

/// The windows hold it.
struct Shared(WeakEntity<Unsent>);

impl Global for Shared {}

impl Unsent {
    /// The one of the app.
    pub(crate) fn of(cx: &mut App) -> Entity<Self> {
        let shared = cx.try_global::<Shared>();
        if let Some(own) = shared.and_then(|shared| shared.0.upgrade()) {
            return own;
        }
        let own = cx.new(Self::new);
        cx.set_global(Shared(own.downgrade()));
        own
    }

    fn new(cx: &mut Context<Self>) -> Self {
        // The last window may close right after a key.
        cx.on_release(|own, cx| {
            if own.save.is_some() {
                own.write(cx);
            }
        })
        .detach();
        let storage = storage(cx);
        let drafts = storage.read(Drafts::NAME);
        let drafts = Drafts::read(drafts.as_deref(), |id| storage.read_bytes(id));
        // Some may be left from the last time.
        let own = drafts.pictures().map(|(id, _)| id);
        storage.keep_bytes(&own.chain([icons::KEPT]).collect());
        Self {
            pictures: drafts.pictures().map(|(id, _)| id.into()).collect(),
            drafts,
            news: Written::new(),
            save: None,
        }
    }

    pub(crate) fn draft(&self, host: &str, whom: For<'_>) -> (&str, Vec<Item>) {
        self.drafts.of(host, whom)
    }

    /// The same for a box that opens, with what other tabs of the browser kept by now.
    pub(crate) fn look(
        &mut self,
        host: &str,
        whom: For<'_>,
        cx: &mut Context<Self>,
    ) -> (String, Vec<Item>) {
        let news = self.join(cx);
        if !news.is_empty() {
            cx.emit(Saved(news));
        }
        let (text, items) = self.drafts.of(host, whom);
        (text.to_owned(), items)
    }

    /// Takes over what there is now in the window `by`.
    pub(crate) fn edit(
        &mut self,
        by: EntityId,
        host: &str,
        whom: For<'_>,
        (text, items): (&str, &[Item]),
        cx: &mut Context<Self>,
    ) {
        let (kept, added) = self.drafts.of(host, whom);
        // A window that took it over from another one says so too.
        if kept == text && added == items {
            return;
        }
        self.drafts.edit(host, whom, text, items, since_1970());
        self.news.insert(whom.key(host), Some(by));
        self.save = Some(cx.spawn(async move |own, cx| {
            cx.background_executor().timer(REST).await;
            let _ = own.update(cx, |own, cx| {
                let mut news = std::mem::take(&mut own.news);
                news.extend(own.write(cx));
                own.save = None;
                cx.emit(Saved(news));
            });
        }));
    }

    /// A picture is there before a message names it, and goes after the last one.
    fn write(&mut self, cx: &App) -> Written {
        let news = self.join(cx);
        let storage = storage(cx);
        let now: BTreeMap<_, _> = self.drafts.pictures().collect();
        for (id, bytes) in &now {
            if !self.pictures.contains(*id) {
                storage.write_bytes(id, bytes);
            }
        }
        storage.write(Drafts::NAME, &self.drafts.write());
        let now: BTreeSet<_> = now.into_keys().collect();
        if self.pictures.iter().any(|id| !now.contains(&**id)) {
            let mut kept = now.clone();
            kept.insert(icons::KEPT);
            storage.keep_bytes(&kept);
        }
        self.pictures = now.into_iter().map(Into::into).collect();
        news
    }

    /// Takes over what others kept since then, and tells what that was.
    fn join(&mut self, cx: &App) -> Written {
        let storage = storage(cx);
        let there = storage.read(Drafts::NAME);
        let there = Drafts::read(there.as_deref(), |id| match self.drafts.picture(id) {
            Some(bytes) => Some(bytes.to_vec()),
            None => storage.read_bytes(id),
        });
        let joined = self.drafts.join(there, since_1970());
        let news = joined.changed(&self.drafts);
        let news = news.map(|key| (key.clone(), None)).collect();
        self.drafts = joined;
        news
    }
}

impl Screens {
    /// As in Paseo, what is written in one window is there in the others a moment later.
    pub(crate) fn follow_unsent(
        &mut self,
        unsent: &Entity<Unsent>,
        Saved(news): &Saved,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = cx.entity_id();
        let is_news = |key: &String| news.get(key).is_some_and(|by| *by != Some(own));
        for (key, own) in self.drafted() {
            if !is_news(&key) {
                continue;
            }
            let (text, items) = unsent.read(cx).drafts.at(&key);
            let text = text.to_owned();
            own.update(cx, |own, cx| {
                if own.text(cx) != text || own.items() != items {
                    own.put_back(&text, items, window, cx);
                }
            });
        }
        // Some tabs have a dot for it.
        if news.keys().any(is_news) {
            self.show_tabs(cx);
        }
    }
}
