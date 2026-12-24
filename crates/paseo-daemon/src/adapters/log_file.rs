//! `daemon.log`. A full disk or a broken path never stops the daemon.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const LARGEST: u64 = 10 * 1024 * 1024;
/// Old files that are kept: `daemon.log.1` is the newest.
const KEPT: u32 = 3;

pub struct LogFile {
    path: PathBuf,
    largest: u64,
    open: Option<(File, u64)>,
}

impl LogFile {
    pub fn new(home: &Path) -> Self {
        Self {
            path: home.join("daemon.log"),
            largest: LARGEST,
            open: None,
        }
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
            .is_some_and(|(_, size)| *size >= self.largest)
        {
            self.open = None;
            for number in (1..KEPT).rev() {
                let _ = fs::rename(self.numbered(number), self.numbered(number + 1));
            }
            fs::rename(&self.path, self.numbered(1))?;
        }
        let (file, size) = match &mut self.open {
            Some(open) => open,
            None => {
                let file = OpenOptions::new()
                    .append(true)
                    .create(true)
                    .mode(0o600)
                    .open(&self.path)?;
                let size = file.metadata()?.len();
                self.open.insert((file, size))
            }
        };
        file.write_all(lines)?;
        *size += lines.len() as u64;
        Ok(())
    }

    fn numbered(&self, number: u32) -> PathBuf {
        self.path.with_extension(format!("log.{number}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn a_full_log_starts_again_and_keeps_the_last_ones() {
        let folder = TestFolder::new();
        let mut log = LogFile::new(&folder.0);
        log.largest = 2;
        for line in ["a\n", "b\n", "c\n", "d\n", "e\n"] {
            log.write(line.as_bytes());
        }
        let read = |name: &str| fs::read_to_string(folder.0.join(name)).ok();
        assert_eq!(read("daemon.log").as_deref(), Some("e\n"));
        assert_eq!(read("daemon.log.1").as_deref(), Some("d\n"));
        assert_eq!(read("daemon.log.3").as_deref(), Some("b\n"));
        assert_eq!(read("daemon.log.4"), None);
    }
}
