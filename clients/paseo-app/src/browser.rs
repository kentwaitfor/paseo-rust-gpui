//! The program with Chromium, which shows web pages in tabs.

use std::env;
use std::io;
use std::path::PathBuf;

use gpui::App;
use paseo_browser_program::{NAME, Program};

use crate::storage;

/// Where it is, unless it is with the app.
const CHOSEN: &str = "PASEO_BROWSER_HOST";
const FOLDER: &str = "browser";

/// Offers web pages, unless there is no place for what they keep. If the program is missing, their
/// tabs say so.
pub(crate) fn offer(cx: &mut App) {
    let Some(data) = storage::folder().map(|folder| folder.join(FOLDER)) else {
        return;
    };
    let start = move || {
        let (engine, told) = Program::start(&place()?, &data)?;
        Ok((Box::new(engine) as _, told))
    };
    paseo_screens::browse_with(Box::new(start), cx);
}

fn place() -> io::Result<PathBuf> {
    let chosen = env::var_os(CHOSEN).filter(|path| !path.is_empty());
    if let Some(chosen) = chosen {
        return Ok(chosen.into());
    }
    let own = env::current_exe()?;
    // On a Mac both are app bundles, and this is where one has the programs of its own.
    if cfg!(target_os = "macos") {
        let place = format!("../Frameworks/{NAME}.app/Contents/MacOS/{NAME}");
        return Ok(own.with_file_name(place));
    }
    Ok(own.with_file_name(FOLDER).join(NAME))
}
