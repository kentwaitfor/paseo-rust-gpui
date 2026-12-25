//! What goes with a message: files that the user chooses on this device. Pictures wait in the box,
//! and all others go to the daemon at once.

use std::io;
use std::path::{Path, PathBuf};

use gpui::{Context, Entity, PathPromptOptions, Window};
use paseo_attachments::{Item, picture_type};
use paseo_client::upload::File;
use paseo_composer_view::{MessageBox, Wanted};

use crate::screens::Screens;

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
    let files = paths.iter().map(|path| {
        Ok(File {
            name: name_of(path),
            mime: type_of(path).unwrap_or(UNKNOWN_TYPE).into(),
            bytes: std::fs::read(path)?.into(),
        })
    });
    files.collect()
}

impl Screens {
    /// Lets the user choose files, which then go with the message in this box.
    pub(crate) fn choose_attachments(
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
                (Ok(Some(paths)), Wanted::Files) => screens.attach_files(own, paths, window, cx),
                (Ok(Some(paths)), _) => Self::attach_pictures(own, paths, window, cx),
                (Err(_), wanted) => {
                    let why = match wanted {
                        Wanted::Files => "Failed to upload file",
                        _ => "Failed to select image",
                    };
                    own.update(cx, |own, cx| own.fail(why.into(), cx));
                }
            });
        })
        .detach();
    }

    pub(crate) fn attach_pictures(
        own: Entity<MessageBox>,
        paths: Vec<PathBuf>,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let executor = cx.background_executor();
        let read = executor.spawn(async move { read_pictures(&paths) });
        cx.spawn_in(window, async move |_, cx| {
            let pictures = read.await;
            own.update(cx, |own, cx| match pictures {
                Ok(pictures) => own.add(pictures, cx),
                Err(_) => own.fail("Failed to select image".into(), cx),
            });
        })
        .detach();
    }

    pub(crate) fn attach_files(
        &self,
        own: Entity<MessageBox>,
        paths: Vec<PathBuf>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let names = paths.iter().map(|path| name_of(path)).collect();
        let upload = own.update(cx, |own, cx| own.uploads(names, cx));
        let executor = cx.background_executor();
        let read = executor.spawn(async move { read_files(&paths) });
        let daemon = self.daemon.clone();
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
                    own.fail(why, cx);
                }
            });
        })
        .detach();
    }
}
