//! The browser asks the user, or puts files where it always does.

use gpui::AsyncApp;
use js_sys::{Array, Uint8Array};
use paseo_network::Announced;
use paseo_screens::Hear;
use paseo_ui::download::Progress;
use wasm_bindgen::prelude::*;
use web_sys::{Blob, HtmlAnchorElement, Url};

use super::{not_kept, words};

/// The browser may still read the file while it asks where to put it.
const READS: std::time::Duration = std::time::Duration::from_secs(60);

/// As in the original, only phones tell how far it is.
pub(super) async fn keep(
    announced: Announced,
    name: &str,
    _: Hear<Progress>,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let mut download = announced.fetch().await.map_err(words)?;
    let pieces = Array::new();
    while let Some(piece) = download.next().await.map_err(words)? {
        pieces.push(&Uint8Array::from(&*piece));
    }
    let link = save(&pieces, name).map_err(|why| not_kept(format!("{why:?}")))?;
    let wait = cx.background_executor().timer(READS);
    cx.foreground_executor()
        .spawn(async move {
            wait.await;
            let _ = Url::revoke_object_url(&link);
        })
        .detach();
    Ok(())
}

fn save(pieces: &Array, name: &str) -> Result<String, JsValue> {
    let file = Blob::new_with_u8_array_sequence(pieces)?;
    let address = Url::create_object_url_with_blob(&file)?;
    let page = web_sys::window().and_then(|window| window.document());
    let page = page.ok_or("There is no page")?;
    let link: HtmlAnchorElement = page.create_element("a")?.dyn_into()?;
    link.set_href(&address);
    link.set_download(name);
    link.set_rel("noopener");
    let body = page.body().ok_or("The page is empty")?;
    body.append_child(&link)?;
    link.click();
    link.remove();
    Ok(address)
}
