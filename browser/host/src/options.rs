//! What the program is started with.

use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str =
    "Usage: paseo-browser-host <folder for its data> [--only-local] [--net-log <file>]";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub data: PathBuf,
    /// Find no host names but `localhost`. For tests.
    pub only_local: bool,
    /// Write down there what goes to the network. For tests.
    pub net_log: Option<PathBuf>,
}

impl Options {
    /// Chromium never gets to see these arguments, so none of them can switch its sandbox off.
    pub fn read(arguments: impl IntoIterator<Item = OsString>) -> Option<Self> {
        let mut arguments = arguments.into_iter();
        let (mut data, mut only_local, mut net_log) = (None, false, None);
        while let Some(argument) = arguments.next() {
            match argument.to_str() {
                Some("--only-local") => only_local = true,
                Some("--net-log") => net_log = Some(arguments.next()?.into()),
                Some(unknown) if unknown.starts_with('-') => return None,
                _ if data.is_some() => return None,
                _ => data = Some(argument.into()),
            }
        }
        Some(Self {
            data: data?,
            only_local,
            net_log,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(arguments: &[&str]) -> Option<Options> {
        Options::read(arguments.iter().map(OsString::from))
    }

    #[test]
    fn takes_the_folder_and_what_tests_need() {
        let options = read(&["/data", "--net-log", "/log", "--only-local"]).unwrap();
        assert_eq!(options.data, PathBuf::from("/data"));
        assert_eq!(options.net_log, Some(PathBuf::from("/log")));
        assert!(options.only_local);
        assert!(!read(&["/data"]).unwrap().only_local);
    }

    #[test]
    fn takes_nothing_that_is_meant_for_chromium() {
        for arguments in [
            &["/data", "--no-sandbox"][..],
            &["--no-sandbox", "/data"],
            &["/data", "--disable-seccomp-filter-sandbox"],
            &["/data", "--net-log"],
            &["/data", "/other"],
            &[],
        ] {
            assert_eq!(read(arguments), None, "{arguments:?}");
        }
    }
}
