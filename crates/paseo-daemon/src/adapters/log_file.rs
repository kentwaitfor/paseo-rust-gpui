//! The daemon's log. A full disk or a broken path never stops the daemon.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::SystemTime;

use jiff::ZonedDateTime;
use jiff::fmt::strtime;

use crate::config::LogPlace;

/// How many files can be put aside in the same minute.
const LAST_NUMBER: u32 = 999;

/// Full files stay next to it, named after the time. As with Paseo, a list next to them says which ones they are.
pub struct LogFile {
    place: LogPlace,
    open: Option<(File, u64)>,
}

impl LogFile {
    pub fn new(place: LogPlace) -> Self {
        Self { place, open: None }
    }

    /// Writes whole lines. After a failure the next line tries to open the file again.
    pub fn write(&mut self, lines: &[u8]) {
        if self.try_write(lines).is_err() {
            self.open = None;
        }
    }

    fn try_write(&mut self, lines: &[u8]) -> io::Result<()> {
        if self.open.is_none() {
            self.open = Some(self.reopen()?);
            self.put_aside_if_full()?;
        }
        if let Some((file, size)) = &mut self.open {
            file.write_all(lines)?;
            *size += lines.len() as u64;
        }
        self.put_aside_if_full()
    }

    fn reopen(&self) -> io::Result<(File, u64)> {
        if let Some(folder) = self.place.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let file = private().append(true).open(&self.place.path)?;
        let size = file.metadata()?.len();
        Ok((file, size))
    }

    fn put_aside_if_full(&mut self) -> io::Result<()> {
        let is_full = |(_, size): &(File, u64)| *size >= self.place.largest;
        if !self.open.as_ref().is_some_and(is_full) {
            return Ok(());
        }
        self.open = None;
        let aside = self.free_name()?;
        fs::rename(&self.place.path, &aside)?;
        self.remember(aside)?;
        self.open = Some(self.reopen()?);
        Ok(())
    }

    fn free_name(&self) -> io::Result<PathBuf> {
        let time =
            strtime::format("%Y%m%d-%H%M", &ZonedDateTime::now()).map_err(io::Error::other)?;
        for number in 1..=LAST_NUMBER {
            let mut name = OsString::from(format!("{time}-{number:02}-"));
            name.push(self.place.path.file_name().unwrap_or_default());
            let path = self.place.path.with_file_name(name);
            if !path.try_exists()? {
                return Ok(path);
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }

    /// Adds the file to the list, and removes the oldest ones on it that are too many.
    fn remember(&self, aside: PathBuf) -> io::Result<()> {
        let mut list = self.place.path.clone().into_os_string();
        list.push(".txt");
        let known = match fs::read(&list) {
            Err(error) if error.kind() == ErrorKind::NotFound => vec![],
            known => known?,
        };
        let known = known.split(|byte| *byte == b'\n');
        let known = known.filter(|path| !path.is_empty());
        let known = known.map(|path| PathBuf::from(OsString::from_vec(path.into())));
        let mut files: Vec<(SystemTime, PathBuf)> = known
            .chain([aside])
            .filter_map(|path| {
                let about = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
                Some((about.modified().ok()?, path))
            })
            .collect();
        files.sort_by_key(|(changed, _)| *changed);
        let kept = usize::try_from(self.place.kept.get()).unwrap_or(usize::MAX);
        for (_, old) in files.drain(..files.len().saturating_sub(kept)) {
            match fs::remove_file(old) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        let mut text = vec![];
        for (_, path) in files {
            text.extend_from_slice(path.as_os_str().as_bytes());
            text.push(b'\n');
        }
        private()
            .write(true)
            .truncate(true)
            .open(list)?
            .write_all(&text)
    }
}

fn private() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.create(true).mode(0o600);
    options
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn a_full_log_starts_again_and_keeps_the_last_ones() {
        let folder = TestFolder::new();
        let logs = folder.0.join("logs");
        let mut log = LogFile::new(LogPlace {
            path: logs.join("own.txt"),
            largest: 4,
            kept: NonZeroU32::new(2).unwrap(),
        });
        let list = || fs::read_to_string(logs.join("own.txt.txt")).unwrap_or_default();
        for text in ["a1\n", "a2\n", "b1\n", "b2\n", "c1\n", "c2\n", "d\n"] {
            log.write(text.as_bytes());
            // The time of a change tells which file is older.
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let listed = list();
        let kept: Vec<_> = listed.lines().collect();
        let texts = kept.iter().map(|path| fs::read_to_string(path).unwrap());
        assert_eq!(texts.collect::<Vec<_>>(), ["b1\nb2\n", "c1\nc2\n"]);
        for path in &kept {
            let name = path.strip_prefix(logs.to_str().unwrap()).unwrap();
            let shape: String = name
                .chars()
                .map(|c| if c.is_ascii_digit() { '0' } else { c })
                .collect();
            assert_eq!(shape, "/00000000-0000-00-own.txt");
        }
        assert_eq!(fs::read_to_string(logs.join("own.txt")).unwrap(), "d\n");
        assert_eq!(fs::read_dir(&logs).unwrap().count(), 4);
    }

    #[test]
    fn a_log_that_was_full_before_is_put_aside_first() {
        let folder = TestFolder::new();
        let path = folder.0.join("daemon.log");
        fs::write(&path, "old\n").unwrap();
        let mut log = LogFile::new(LogPlace {
            path: path.clone(),
            largest: 4,
            kept: NonZeroU32::MIN,
        });
        log.write(b"n\n");
        assert_eq!(fs::read_to_string(&path).unwrap(), "n\n");
        let list = fs::read_to_string(folder.0.join("daemon.log.txt")).unwrap();
        assert_eq!(fs::read_to_string(list.trim_end()).unwrap(), "old\n");
    }
}
