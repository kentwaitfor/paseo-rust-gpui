//! Keeps files of the daemon on this device.

#[cfg(target_family = "wasm")]
mod browser;
#[cfg(not(target_family = "wasm"))]
mod disk;
#[cfg(target_os = "ios")]
mod share;

use gpui::{App, Task};
use paseo_client::files::ReadFile;
use paseo_client::files::download::{NotDownloaded, safe_name};
use paseo_network::Client;
use paseo_screens::Hear;
use paseo_ui::download::Progress;

#[cfg(target_family = "wasm")]
use browser::keep;
#[cfg(not(target_family = "wasm"))]
use disk::keep;

use crate::daemon::why;

pub(crate) fn download(
    client: Client,
    file: ReadFile,
    hear: Hear<Progress>,
    cx: &mut App,
) -> Task<Result<(), String>> {
    cx.spawn(async move |cx| {
        let announced = client.announce(&file).await.map_err(words)?;
        let name = announced.name.as_deref();
        let own = file.path.rsplit(['/', '\\']).next();
        let name = safe_name(name.or(own).unwrap_or_default());
        keep(announced, &name, hear, cx).await
    })
}

fn words(failure: NotDownloaded) -> String {
    match failure {
        NotDownloaded::NotAsked(failure) => why(failure),
        failure => failure.to_string(),
    }
}

/// What the user reads if the device is the reason.
fn not_kept(why: impl std::fmt::Display) -> String {
    crate::say(&format!("A download was not kept: {why}"));
    NotDownloaded::Lost.to_string()
}
