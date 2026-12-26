//! The icons of projects: which ones to ask the daemons for, and those that are kept for the next
//! start of the app.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, AsyncApp, Context, Entity, Global, Task, WeakEntity};
use paseo_attachments::written_out;
use paseo_protocol::WorkspaceProjectDescriptorPayload;
use paseo_ui::content::Picture;
use paseo_ui::project_tile::ProjectIcons;
use paseo_ui::storage::{Storage, storage};
use paseo_workspaces::{HostId, ProjectHome, pictured};
use serde_json::{Value, json};

use crate::daemon::{Answer, Daemon};
use crate::screens::Screens;

/// Where they are kept.
pub(crate) const KEPT: &str = "project-icon-cache";
const VERSION: u64 = 1;
const MOST: usize = 512;
/// So long after a new one, all are kept.
const REST: Duration = Duration::from_millis(250);
/// After each of these, a daemon is asked again.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// A picture as a daemon sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectIcon {
    /// What kind it is, such as "image/png".
    pub mime: String,
    /// The bytes in base64.
    pub data: String,
}

/// Which icon of a project is meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconOf {
    Project(String),
    /// The one that is in a folder. Older daemons know no other.
    Folder(String),
}

/// How a daemon gives out the icons of its projects.
pub trait HasIcons {
    /// `None` if there is none.
    fn project_icon(&self, of: IconOf) -> Answer<Option<ProjectIcon>>;
}

impl ProjectIcon {
    fn read(kept: &Value) -> Option<Self> {
        let text = |name: &str| Some(kept.get(name)?.as_str()?.to_owned());
        Some(Self {
            mime: text("mimeType")?,
            data: text("data")?,
        })
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        written_out(&format!("data:{};base64,{}", self.mime, self.data))
    }
}

/// An icon that may change only together with its revision. `None` is known as well.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    home: ProjectHome,
    revision: String,
    icon: Option<ProjectIcon>,
}

impl Entry {
    fn read(kept: &Value) -> Option<Self> {
        let text = |name: &str| Some(kept.get(name)?.as_str()?.to_owned());
        Some(Self {
            home: ProjectHome {
                host: HostId(text("serverId")?),
                id: text("projectId")?,
            },
            revision: text("revision")?,
            icon: match kept.get("icon")? {
                Value::Null => None,
                icon => Some(ProjectIcon::read(icon)?),
            },
        })
    }

    fn write(&self) -> Value {
        let icon = self.icon.as_ref();
        json!({
            "serverId": self.home.host.0,
            "projectId": self.home.id,
            "revision": self.revision,
            "icon": icon.map(|icon| json!({"data": icon.data, "mimeType": icon.mime})),
        })
    }
}

/// Those that are kept, the oldest first.
#[derive(Debug, Default)]
struct Kept(Vec<Entry>);

impl Kept {
    /// Something in another shape counts as nothing.
    fn read(storage: &dyn Storage) -> Self {
        let kept = storage.read_bytes(KEPT);
        let kept: Option<Value> = kept.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let kept = kept.filter(|kept| kept.get("version") == Some(&VERSION.into()));
        let all = kept
            .as_ref()
            .and_then(|kept| kept.get("entries")?.as_array());
        Self(all.into_iter().flatten().filter_map(Entry::read).collect())
    }

    fn write(&self, storage: &dyn Storage) {
        let entries: Vec<_> = self.0.iter().map(Entry::write).collect();
        let all = json!({"version": VERSION, "entries": entries});
        storage.write_bytes(KEPT, all.to_string().as_bytes());
    }

    fn get(&self, home: &ProjectHome, revision: &str) -> Option<&Entry> {
        let mut all = self.0.iter();
        all.find(|own| own.home == *home && own.revision == revision)
    }

    fn insert(&mut self, new: Entry) {
        self.0
            .retain(|own| own.home != new.home || own.revision != new.revision);
        self.0.push(new);
        self.0.drain(..self.0.len().saturating_sub(MOST));
    }
}

/// What an answer is good for. With another one, the icon is not the same any more.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    /// `None` until the daemon has said what it can do.
    of: Option<IconOf>,
    revision: String,
    /// Whether the daemon itself says which icon is the current one, so that it can be kept.
    is_told: bool,
}

impl Wanted {
    /// `None` for a project that has no folder, and so no icon.
    fn new(project: &WorkspaceProjectDescriptorPayload, has_custom: Option<bool>) -> Option<Self> {
        let folder = project.project_root_path.trim();
        if project.project_id.is_empty() || folder.is_empty() {
            return None;
        }
        let told = project.project_icon_revision.as_ref();
        let told = told.filter(|revision| !revision.is_empty());
        let custom = project.project_custom_icon_revision.as_ref();
        let custom = custom.and_then(Option::as_ref);
        let revision = told.or(custom).cloned();
        Some(Self {
            of: has_custom.map(|has_custom| {
                if has_custom {
                    IconOf::Project(project.project_id.clone())
                } else {
                    IconOf::Folder(folder.into())
                }
            }),
            revision: revision.unwrap_or_else(|| "automatic".into()),
            is_told: told.is_some(),
        })
    }

    /// Whether the same picture is meant.
    fn is_as(&self, other: &Self) -> bool {
        match (&self.of, &other.of) {
            // An older daemon says nothing about its icons, so only the folder counts.
            (Some(IconOf::Folder(own)), Some(IconOf::Folder(other))) => own == other,
            _ => self.revision == other.revision,
        }
    }
}

enum State {
    /// Nobody asked yet.
    Unknown,
    Asked(#[expect(dead_code, reason = "it runs as long as it is here")] Task<()>),
    Known,
    /// It is asked for again after the next connection.
    Failed,
}

struct Loaded {
    wanted: Wanted,
    state: State,
}

/// The icons of all projects, for all windows of the app.
pub(crate) struct Icons {
    kept: Kept,
    all: BTreeMap<ProjectHome, Loaded>,
    /// Runs as long as there are news.
    save: Option<Task<()>>,
}

/// The windows hold it.
struct Shared(WeakEntity<Icons>);

impl Global for Shared {}

impl Icons {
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
        cx.on_release(|own, cx| {
            if own.save.is_some() {
                own.kept.write(&*storage(cx));
            }
        })
        .detach();
        cx.default_global::<ProjectIcons>();
        Self {
            kept: Kept::read(&*storage(cx)),
            all: BTreeMap::new(),
            save: None,
        }
    }

    fn follow(
        &mut self,
        home: ProjectHome,
        wanted: Wanted,
        daemon: Option<&Rc<dyn Daemon>>,
        cx: &mut Context<Self>,
    ) {
        let before = self.all.get_mut(&home);
        if let Some(before) = before.filter(|before| before.wanted.is_as(&wanted)) {
            before.wanted = wanted.clone();
            if daemon.is_none() && matches!(before.state, State::Failed) {
                before.state = State::Unknown;
            }
        } else {
            let kept = self.kept.get(&home, &wanted.revision);
            let kept = kept
                .filter(|_| wanted.is_told)
                .map(|kept| kept.icon.clone());
            let state = match &kept {
                Some(_) => State::Known,
                None => State::Unknown,
            };
            let loaded = Loaded {
                wanted: wanted.clone(),
                state,
            };
            let had_another = self.all.insert(home.clone(), loaded).is_some();
            match kept.flatten() {
                Some(icon) => Self::show(home.clone(), wanted.clone(), icon, cx),
                None if had_another => clear(&home, cx),
                None => {}
            }
        }
        self.ask(home, &wanted, daemon, cx);
    }

    fn ask(
        &mut self,
        home: ProjectHome,
        wanted: &Wanted,
        daemon: Option<&Rc<dyn Daemon>>,
        cx: &mut Context<Self>,
    ) {
        let Some((loaded, daemon)) = self.all.get_mut(&home).zip(daemon) else {
            return;
        };
        let (State::Unknown, Some(of)) = (&loaded.state, wanted.of.clone()) else {
            return;
        };
        let (daemon, wanted) = (daemon.clone(), wanted.clone());
        loaded.state = State::Asked(cx.spawn(async move |icons, cx| {
            let answer = ask(&*daemon, of, cx).await;
            // The answer may come after the last window closed.
            let _ = icons.update(cx, |icons, cx| icons.hear(home, wanted, answer, cx));
        }));
    }

    fn hear(
        &mut self,
        home: ProjectHome,
        wanted: Wanted,
        answer: Option<Option<ProjectIcon>>,
        cx: &mut Context<Self>,
    ) {
        let Some(loaded) = self.all.get_mut(&home) else {
            return;
        };
        let Some(icon) = answer else {
            loaded.state = State::Failed;
            return;
        };
        loaded.state = State::Known;
        if wanted.is_told {
            self.kept.insert(Entry {
                home: home.clone(),
                revision: wanted.revision.clone(),
                icon: icon.clone(),
            });
            self.save_soon(cx);
        }
        if let Some(icon) = icon {
            Self::show(home, wanted, icon, cx);
        }
    }

    /// Reads the picture beside everything else.
    fn show(home: ProjectHome, wanted: Wanted, icon: ProjectIcon, cx: &mut Context<Self>) {
        let renderer = cx.svg_renderer();
        let picture = cx.background_spawn(async move {
            let bytes = icon.bytes();
            bytes.map_or(Picture::Unavailable, |bytes| {
                Picture::read(bytes, &renderer)
            })
        });
        cx.spawn(async move |icons, cx| {
            let picture = picture.await;
            let _ = icons.update(cx, |icons, cx| {
                let now = icons.all.get(&home);
                if now.is_some_and(|now| now.wanted.is_as(&wanted)) {
                    let icons = cx.global_mut::<ProjectIcons>();
                    icons.show(&home.host.0, &home.id, picture);
                    cx.refresh_windows();
                }
            });
        })
        .detach();
    }

    fn save_soon(&mut self, cx: &mut Context<Self>) {
        if self.save.is_some() {
            return;
        }
        self.save = Some(cx.spawn(async move |icons, cx| {
            cx.background_executor().timer(REST).await;
            let _ = icons.update(cx, |icons, cx| {
                icons.save = None;
                icons.kept.write(&*storage(cx));
            });
        }));
    }

    /// The user does not want this daemon any more.
    pub(crate) fn forget_host(&mut self, host: &HostId, cx: &mut Context<Self>) {
        self.all.retain(|home, _| home.host != *host);
        cx.global_mut::<ProjectIcons>().forget_host(&host.0);
        let before = self.kept.0.len();
        self.kept.0.retain(|own| own.home.host != *host);
        if self.kept.0.len() != before {
            self.save_soon(cx);
        }
    }
}

fn clear(home: &ProjectHome, cx: &mut App) {
    let icons = cx.global_mut::<ProjectIcons>();
    icons.clear(&home.host.0, &home.id);
    cx.refresh_windows();
}

/// `None` if the daemon does not say it, also after some time.
async fn ask(daemon: &dyn Daemon, of: IconOf, cx: &AsyncApp) -> Option<Option<ProjectIcon>> {
    for pause in PAUSES {
        if let Ok(icon) = daemon.project_icon(of.clone()).await {
            return Some(icon);
        }
        cx.background_executor().timer(pause).await;
    }
    daemon.project_icon(of).await.ok()
}

impl Screens {
    /// Asks for the icons that nobody has asked for, once their daemons are there.
    pub(crate) fn follow_icons(&self, cx: &mut Context<Self>) {
        let hosts = self.hosts.ids().map(|host| {
            let told = self.hosts.told(host);
            (host.clone(), (&told.directory.workspaces).into())
        });
        let homes = pictured(&hosts.collect::<Vec<_>>());
        let homes = homes
            .into_iter()
            .map(|(key, home)| (key.0, (home.host.0, home.id)));
        let homes = homes.collect();
        self.icons.update(cx, |icons, cx| {
            let shown = cx.default_global::<ProjectIcons>();
            shown.stand_for(homes);
            for host in self.hosts.ids() {
                let told = self.hosts.told(host);
                let daemon = self.hosts.daemon(host).filter(|_| told.is_connected);
                for project in told.directory.workspaces.projects() {
                    if let Some(wanted) = Wanted::new(project, told.has_custom_icons) {
                        let home = ProjectHome {
                            host: host.clone(),
                            id: project.project_id.clone(),
                        };
                        icons.follow(home, wanted, daemon, cx);
                    }
                }
            }
        });
    }
}
