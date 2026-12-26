//! What goes with a message: files that the user chooses on this device. Pictures wait in the box,
//! and all others go to the daemon at once.

use std::io;
use std::path::{Path, PathBuf};

use gpui::{Context, Entity, IntoElement, PathPromptOptions, Window};
use paseo_attachments::{Item, picture_type};
use paseo_client::upload::File;
use paseo_composer_view::{MessageBox, Wanted};
use paseo_ui::drop_zone::DropZone;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::HostId;

use crate::screens::Screens;

/// Paseo says this only on a phone, and nothing elsewhere.
const FAILED_TO_SELECT: &str = "Failed to select image";
pub(crate) const FAILED_TO_PASTE: &str = "Failed to paste image";
const UNKNOWN_TYPE: &str = "application/octet-stream";

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

fn type_of(path: &Path) -> Option<&'static str> {
    picture_type(&name_of(path))
}

fn read_pictures(paths: &[PathBuf]) -> io::Result<Vec<Item>> {
    let pictures = paths.iter().map(|path| {
        let mime = type_of(path).ok_or(io::ErrorKind::InvalidData)?;
        let bytes = std::fs::read(path)?;
        Ok(Item::picture(name_of(path), mime, bytes))
    });
    pictures.collect()
}

fn read_files(paths: &[PathBuf]) -> io::Result<Vec<File>> {
    paths.iter().map(|path| read_file(path)).collect()
}

pub(crate) fn read_file(path: &Path) -> io::Result<File> {
    Ok(File {
        name: name_of(path),
        mime: type_of(path).unwrap_or(UNKNOWN_TYPE).into(),
        bytes: std::fs::read(path)?.into(),
    })
}

impl Screens {
    /// Lets the user choose files, which then go with the message in this box.
    pub(crate) fn choose_attachments(
        host: Option<HostId>,
        own: Entity<MessageBox>,
        wanted: Wanted,
        window: &Window,
        cx: &Context<Self>,
    ) {
        // GPUI's dialog can't offer pictures only, so others are refused later.
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |screens, cx| {
            // The app is closing if there is no answer.
            let Ok(chosen) = chosen.await else { return };
            let _ = screens.update_in(cx, |screens, window, cx| match (chosen, wanted) {
                (Ok(None), _) => {}
                (Ok(Some(paths)), Wanted::Files) => {
                    screens.attach_files(host.as_ref(), own, paths, window, cx);
                }
                (Ok(Some(paths)), _) => {
                    Self::attach_pictures(own, paths, FAILED_TO_SELECT, window, cx);
                }
                (Err(_), wanted) => {
                    let why = match wanted {
                        Wanted::Files => "Failed to upload file",
                        _ => FAILED_TO_SELECT,
                    };
                    toast::show(Toast::error(why), cx);
                }
            });
        })
        .detach();
    }

    /// Says `failed` if one of them can't be read.
    pub(crate) fn attach_pictures(
        own: Entity<MessageBox>,
        paths: Vec<PathBuf>,
        failed: &'static str,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let executor = cx.background_executor();
        let read = executor.spawn(async move { read_pictures(&paths) });
        cx.spawn_in(window, async move |_, cx| {
            let pictures = read.await;
            own.update(cx, |own, cx| match pictures {
                Ok(pictures) => own.add(pictures, cx),
                Err(_) => {
                    toast::show(Toast::error(failed), cx);
                }
            });
        })
        .detach();
    }

    /// The files go to this daemon, which keeps them for the agent.
    pub(crate) fn attach_files(
        &self,
        host: Option<&HostId>,
        own: Entity<MessageBox>,
        paths: Vec<PathBuf>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(daemon) = host.and_then(|host| self.hosts.daemon(host)).cloned() else {
            return;
        };
        let names = paths.iter().map(|path| name_of(path)).collect();
        let upload = own.update(cx, |own, cx| own.uploads(names, cx));
        let executor = cx.background_executor();
        let read = executor.spawn(async move { read_files(&paths) });

        cx.spawn_in(window, async move |_, cx| {
            let kept = match read.await {
                Ok(files) => {
                    let kept = daemon.keep_files(files).await;
                    kept.map_err(|why| why.to_string())
                }
                Err(why) => Err(why.to_string()),
            };
            own.update(cx, |own, cx| {
                let (files, why) = match kept {
                    Ok(files) => (files, None),
                    Err(why) => (vec![], Some(why)),
                };
                let files = files.into_iter().map(Item::File).collect();
                own.uploaded(&upload, files, cx);
                if let Some(why) = why {
                    toast::show(Toast::error(why), cx);
                }
            });
        })
        .detach();
    }

    /// Takes files that are dropped anywhere on this chat into its box.
    pub(crate) fn with_drops(
        &self,
        name: &str,
        host: Option<HostId>,
        own: Option<Entity<MessageBox>>,
        chat: impl IntoElement,
        cx: &Context<Self>,
    ) -> DropZone {
        let is_refusing = own.as_ref().is_none_or(|own| own.read(cx).is_busy());
        let screens = cx.weak_entity();
        let (zone_box, zone_screens) = (own.clone(), screens.clone());
        let zone = DropZone::new(format!("drop-{name}"), chat, move |paths, window, cx| {
            let Some(own) = own.clone() else { return };
            // The app is closing if they are gone.
            let _ = screens.update(cx, |screens, cx| {
                screens.take_drop(host.as_ref(), own, paths, window, cx);
            });
        });
        let zone = zone.takes_file(move |file, window, cx| {
            let Some(own) = &zone_box else { return };
            let _ = zone_screens.update(cx, |screens, cx| {
                screens.take_dropped_file(own, file, window, cx);
            });
        });
        zone.refusing(is_refusing)
    }

    fn take_drop(
        &self,
        host: Option<&HostId>,
        own: Entity<MessageBox>,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (pictures, files): (Vec<_>, Vec<_>) =
            paths.into_iter().partition(|path| type_of(path).is_some());
        if !pictures.is_empty() {
            Self::take_dropped_pictures(own.clone(), pictures, window, cx);
        }
        if files.is_empty() {
            return;
        }
        if !own.read(cx).is_connected() {
            let why = "Daemon client is disconnected";
            toast::show(Toast::error(why), cx);
            return;
        }
        own.update(cx, |own, cx| own.focus(window, cx));
        self.attach_files(host, own, files, window, cx);
    }

    /// As in Paseo, nothing is said about those that can't be read.
    fn take_dropped_pictures(
        own: Entity<MessageBox>,
        paths: Vec<PathBuf>,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let executor = cx.background_executor();
        let read = executor.spawn(async move { read_pictures(&paths) });
        cx.spawn_in(window, async move |_, cx| {
            let Ok(pictures) = read.await else { return };
            // The app is closing if there is no window.
            let _ = own.update_in(cx, |own, window, cx| {
                own.add(pictures, cx);
                own.focus(window, cx);
            });
        })
        .detach();
    }
}
