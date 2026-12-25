//! The daemon's log. A full disk or a broken path never stops the daemon.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use crate::config::LogPlace;

pub struct LogFile {
    /// Full files stay next to it: `daemon.log.1` is the newest.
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
        if self
            .open
            .as_ref()
            .is_some_and(|(_, size)| *size >= self.place.largest)
        {
            self.open = None;
            for number in (1..self.place.kept.get()).rev() {
                let _ = fs::rename(self.numbered(number), self.numbered(number + 1));
            }
            fs::rename(&self.place.path, self.numbered(1))?;
        }
        let (file, size) = match &mut self.open {
            Some(open) => open,
            None => {
                if let Some(folder) = self.place.path.parent() {
                    fs::create_dir_all(folder)?;
                }
                let file = OpenOptions::new()
                    .append(true)
                    .create(true)
                    .mode(0o600)
                    .open(&self.place.path)?;
                let size = file.metadata()?.len();
                self.open.insert((file, size))
            }
        };
        file.write_all(lines)?;
        *size += lines.len() as u64;
        Ok(())
    }

    fn numbered(&self, number: u32) -> PathBuf {
        let mut path = self.place.path.clone().into_os_string();
        path.push(format!(".{number}"));
        path.into()
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn a_full_log_starts_again_and_keeps_the_last_ones() {
        let folder = TestFolder::new();
        let mut log = LogFile::new(LogPlace {
            path: folder.0.join("logs/own.txt"),
            largest: 2,
            kept: NonZeroU32::new(2).unwrap(),
        });
        for line in ["a\n", "b\n", "c\n", "d\n", "e\n"] {
            log.write(line.as_bytes());
        }
        let read = |name: &str| fs::read_to_string(folder.0.join("logs").join(name)).ok();
        assert_eq!(read("own.txt").as_deref(), Some("e\n"));
        assert_eq!(read("own.txt.1").as_deref(), Some("d\n"));
        assert_eq!(read("own.txt.2").as_deref(), Some("c\n"));
        assert_eq!(read("own.txt.3"), None);
    }
}
