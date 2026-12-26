//! On a Mac and on Linux the user says where to put a file, and on a phone what to do with it.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::AsyncApp;
use paseo_client::files::download::NotDownloaded;
use paseo_network::Announced;
use paseo_screens::Hear;
use paseo_ui::download::Progress;
use tokio::sync::watch;

use super::{not_kept, words};

/// More than this would only make the window draw more often.
const NEWS: Duration = Duration::from_millis(100);

/// A file in a folder of its own, until the user has it.
struct Waiting {
    folder: PathBuf,
    file: PathBuf,
}

impl Waiting {
    fn new(name: &str) -> io::Result<(Self, File)> {
        let id = uuid::Uuid::new_v4().simple();
        let folder = std::env::temp_dir().join(format!("paseo-rust-download-{id}"));
        fs::create_dir(&folder)?;
        let waiting = Self {
            file: folder.join(name),
            folder,
        };
        let file = File::create_new(&waiting.file)?;
        Ok((waiting, file))
    }

    #[cfg(not(target_os = "ios"))]
    fn move_to(self, place: &std::path::Path) -> io::Result<()> {
        // It may be on another disk.
        fs::rename(&self.file, place).or_else(|_| fs::copy(&self.file, place).map(drop))
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

enum Failure {
    Download(NotDownloaded),
    Disk(io::Error),
}

/// As in the original, only phones tell how far it is.
pub(super) async fn keep(
    announced: Announced,
    name: &str,
    mut hear: Hear<Progress>,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let (tell, mut told) = watch::channel(None);
    let (waiting, file) = Waiting::new(name).map_err(not_kept)?;
    // A slow disk must not stop the window.
    let writing = tokio::spawn(async move { write(announced, file, &tell).await });
    while told.changed().await.is_ok() {
        let progress = *told.borrow_and_update();
        if let Some(progress) = progress.filter(|_| cfg!(target_os = "ios")) {
            cx.update(|cx| hear(progress, cx));
        }
    }
    match writing.await {
        Ok(Ok(())) => hand_over(waiting, name, cx),
        Ok(Err(Failure::Download(failure))) => Err(words(failure)),
        Ok(Err(Failure::Disk(error))) => Err(not_kept(error)),
        Err(error) => Err(not_kept(error)),
    }
}

async fn write(
    announced: Announced,
    mut file: File,
    tell: &watch::Sender<Option<Progress>>,
) -> Result<(), Failure> {
    let began = Instant::now();
    let mut download = announced.fetch().await.map_err(Failure::Download)?;
    let (mut done, mut told) = (0, None::<Instant>);
    while let Some(piece) = download.next().await.map_err(Failure::Download)? {
        file.write_all(&piece).map_err(Failure::Disk)?;
        done += piece.len() as u64;
        if let Some(size) = download.size()
            && told.is_none_or(|told| told.elapsed() >= NEWS)
        {
            told = Some(Instant::now());
            tell.send_replace(Progress::new(done, size, began.elapsed()));
        }
    }
    Ok(())
}

/// The file stays in its folder, because nobody tells when the other app has read it. The system
/// clears such folders.
#[cfg(target_os = "ios")]
fn hand_over(waiting: Waiting, _: &str, _: &mut AsyncApp) -> Result<(), String> {
    let waiting = std::mem::ManuallyDrop::new(waiting);
    super::share::share(&waiting.file);
    Ok(())
}

#[cfg(not(target_os = "ios"))]
fn hand_over(waiting: Waiting, name: &str, cx: &mut AsyncApp) -> Result<(), String> {
    let place = cx.update(|cx| cx.prompt_for_new_path(&downloads(), Some(name)));
    cx.spawn(async move |cx| {
        let result = match place.await {
            Ok(Ok(Some(place))) => waiting.move_to(&place).map_err(not_kept),
            // The user does not want it any more.
            Ok(Ok(None)) | Err(_) => Ok(()),
            Ok(Err(error)) => Err(not_kept(error)),
        };
        if let Err(why) = result {
            cx.update(|cx| {
                paseo_ui::toast::show(paseo_ui::toast::Toast::error(why), cx);
            });
        }
    })
    .detach();
    Ok(())
}

#[cfg(not(target_os = "ios"))]
fn downloads() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

#[cfg(all(test, not(target_os = "ios")))]
mod tests {
    use super::*;

    #[test]
    fn a_file_goes_where_the_user_wants_it() {
        let (waiting, mut file) = Waiting::new("a.txt").unwrap();
        file.write_all(b"one").unwrap();
        let folder = waiting.folder.clone();
        let place = folder.with_extension("txt");
        fs::write(&place, "what was there").unwrap();
        waiting.move_to(&place).unwrap();
        assert_eq!(fs::read(&place).unwrap(), b"one");
        assert!(!folder.exists());
        fs::remove_file(place).unwrap();
    }
}
