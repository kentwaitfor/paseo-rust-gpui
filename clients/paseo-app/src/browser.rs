//! The program with Chromium, which shows web pages in tabs. On a Mac it is still to come.

use std::env;
use std::io;
use std::path::PathBuf;

use gpui::App;
use paseo_browser_program::{NAME, Program};

use crate::storage;

/// Where it is, unless it is in the folder `browser` beside the app.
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
    Ok(env::current_exe()?.with_file_name(FOLDER).join(NAME))
}
