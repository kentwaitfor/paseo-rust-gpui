//! Files that the user keeps on the own device.

use gpui::App;
use paseo_client::files::ReadFile;
use paseo_ui::download;

use crate::daemon::Daemon;

/// It goes on, whatever the user looks at meanwhile.
pub(crate) fn download(file: ReadFile, daemon: &dyn Daemon, cx: &mut App) {
    let name = file.path.rsplit(['/', '\\']).next().unwrap_or(&file.path);
    let id = download::begin(name.to_owned(), cx);
    let hear = move |progress, cx: &mut App| download::progress(id, progress, cx);
    let done = daemon.download(file, Box::new(hear), cx);
    cx.spawn(async move |cx| {
        let result = done.await;
        cx.update(|cx| download::end(id, result, cx));
    })
    .detach();
}
