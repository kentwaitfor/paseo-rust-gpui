//! How many files the daemon may have open.

use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// No system needs more, and macOS refuses a limit that is far above its own.
const ENOUGH: u64 = 1 << 20;

/// Raises the limit as far as the system lets us, as Node does for Paseo when it starts. Programs
/// that the daemon starts get the same limit.
///
/// An app that is opened on macOS may only have 256 files open at first. Watching one workspace
/// already takes about 26, because the system keeps each folder above it open.
pub fn allow_many() {
    let limit = getrlimit(Resource::Nofile);
    let Some(now) = limit.current else {
        return;
    };
    highest(now, limit.maximum, |wanted| {
        let new = Rlimit {
            current: Some(wanted),
            ..limit
        };
        setrlimit(Resource::Nofile, new).is_ok()
    });
}

/// Finds the highest limit that `set` takes, and leaves it set.
fn highest(now: u64, maximum: Option<u64>, mut set: impl FnMut(u64) -> bool) {
    let top = maximum.unwrap_or(ENOUGH);
    if now >= top || set(top) {
        return;
    }
    let (mut works, mut fails) = (now, top);
    while works + 1 < fails {
        let wanted = works + (fails - works) / 2;
        if set(wanted) {
            works = wanted;
        } else {
            fails = wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The limit in the end, on a system that takes at most `most`.
    fn found(now: u64, maximum: Option<u64>, most: u64) -> u64 {
        let mut limit = now;
        highest(now, maximum, |wanted| {
            let is_fine = wanted <= most;
            if is_fine {
                limit = wanted;
            }
            is_fine
        });
        limit
    }

    #[test]
    fn the_limit_becomes_as_high_as_the_system_takes() {
        assert_eq!(found(256, None, u64::MAX), ENOUGH);
        assert_eq!(found(256, None, 10_240), 10_240);
        assert_eq!(found(1_024, Some(4_096), u64::MAX), 4_096);
        assert_eq!(found(1_024, Some(4_096), 3_000), 3_000);
    }

    #[test]
    fn a_limit_that_is_high_enough_stays() {
        assert_eq!(found(4_096, Some(4_096), u64::MAX), 4_096);
        assert_eq!(found(ENOUGH * 2, None, u64::MAX), ENOUGH * 2);
        assert_eq!(found(256, None, 256), 256);
    }
}
