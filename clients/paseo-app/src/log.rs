//! What the app did, in a file for whoever looks for a fault. Never what somebody wrote, a key or a
//! link for pairing.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// As in Paseo, the file before this one is kept too.
const MOST: u64 = 1024 * 1024;
/// How many lines the report about the app shows.
const TAIL: usize = 100;

/// Without it, nothing is written. So a test leaves nothing behind.
static FILE: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn start(folder: &Path) {
    // The first one stays.
    let _ = FILE.set(folder.join("logs/main.log"));
    write(&format!("Paseo {} starts", env!("CARGO_PKG_VERSION")));
}

pub(crate) fn write(what: &str) {
    let Some(file) = FILE.get() else { return };
    let time = jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S%.3f");
    if let Err(why) = add(file, &format!("[{time}] {what}\n")) {
        eprintln!("The log can't be written: {why}");
    }
}

/// The last lines.
pub(crate) fn tail() -> io::Result<String> {
    FILE.get()
        .map_or_else(|| Ok(String::new()), |file| end(file))
}

fn add(file: &Path, text: &str) -> io::Result<()> {
    if fs::metadata(file).is_ok_and(|file| file.len() >= MOST) {
        fs::rename(file, file.with_extension("old.log"))?;
    }
    if let Some(folder) = file.parent() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
    }
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(file)?;
    // In one piece, because the app may run twice.
    file.write_all(text.as_bytes())
}

fn end(file: &Path) -> io::Result<String> {
    let text = match fs::read(file) {
        Ok(text) => text,
        Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(why) => return Err(why),
    };
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<_> = text.lines().filter(|line| !line.is_empty()).collect();
    Ok(lines[lines.len().saturating_sub(TAIL)..].join("\n"))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("paseo-log-{name}-{}", std::process::id()));
        // One that was left over would hold older lines.
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn the_report_gets_the_last_lines() {
        let folder = folder("tail");
        let file = folder.join("logs/main.log");
        assert_eq!(end(&file).expect("no file is fine"), "");
        for line in 0..150 {
            add(&file, &format!("{line}\n\n")).expect("a line");
        }
        let text = end(&file).expect("the file");
        assert!(text.starts_with("50\n51\n") && text.ends_with("\n149"));
        let mode = fs::metadata(&file).expect("a file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        fs::remove_dir_all(folder).expect("it is there");
    }

    #[test]
    fn a_full_file_makes_room() {
        let folder = folder("full");
        let file = folder.join("logs/main.log");
        add(&file, &"x".repeat(MOST as usize)).expect("a file");
        add(&file, "new\n").expect("a line");
        assert_eq!(end(&file).expect("the file"), "new");
        let old = fs::metadata(folder.join("logs/main.old.log")).expect("the old one");
        assert_eq!(old.len(), MOST);
        fs::remove_dir_all(folder).expect("it is there");
    }
}
