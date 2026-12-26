//! The files of the schedules, one for each. They have the names and the form of Paseo's.

use std::io;
use std::path::{Path, PathBuf};

use paseo_core::schedules::{Schedule, ScheduleId};
use paseo_protocol::StoredSchedule;

use super::form::{shown, stored};
use crate::adapters::files::{private_folder, read_optional, write_private};

pub struct Files {
    folder: PathBuf,
}

impl Files {
    pub fn new(home: &Path) -> Self {
        Self {
            folder: home.join("schedules"),
        }
    }

    /// Every schedule. A file that nobody understands stays where it is.
    pub fn read(&self) -> io::Result<Vec<Schedule>> {
        private_folder(&self.folder)?;
        let mut all = vec![];
        for entry in self.folder.read_dir()? {
            let path = entry?.path();
            let is_one = path.extension().is_some_and(|end| end == "json");
            if !is_one || !path.is_file() || path.is_symlink() {
                continue;
            }
            let Some(text) = read_optional(&path)? else {
                continue;
            };
            let schedule = serde_json::from_str::<StoredSchedule>(&text)
                .map_err(|error| error.to_string())
                .and_then(|schedule| stored(schedule).map_err(|error| error.to_string()));
            match schedule {
                Ok(schedule) if path == self.of(&schedule.id) => all.push(schedule),
                Ok(schedule) => tracing::error!(
                    file = %path.display(),
                    schedule = schedule.id.as_str(),
                    "skipping a schedule file whose name does not match its id"
                ),
                Err(error) => {
                    tracing::error!(error, file = %path.display(), "skipping an invalid schedule file");
                }
            }
        }
        Ok(all)
    }

    pub fn write(&self, schedule: &Schedule) -> io::Result<()> {
        let text = serde_json::to_vec_pretty(&shown(schedule))?;
        write_private(&self.of(&schedule.id), text)
    }

    pub fn delete(&self, id: &ScheduleId) -> io::Result<()> {
        match std::fs::remove_file(self.of(id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn of(&self, id: &ScheduleId) -> PathBuf {
        self.folder.join(format!("{}.json", id.as_str()))
    }
}
