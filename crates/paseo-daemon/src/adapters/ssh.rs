//! Reads the user's settings for SSH, through `ssh` itself.

use std::process::Stdio;
use std::time::Duration;

use paseo_core::remotes::plain_host;

use super::program::command;
use crate::adapters::starting::output_of;

const LIMIT: Duration = Duration::from_secs(5);

/// The host that a name stands for, such as `work` in `git@work:owner/name`. It connects to nothing. A name that
/// stands for nothing else is returned as it is. `None` if `ssh` cannot say.
pub async fn host_of(name: &str) -> Option<String> {
    let mut ssh = command("ssh");
    ssh.args(["-G", "--", name])
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let ran = tokio::time::timeout(LIMIT, output_of(&mut ssh))
        .await
        .ok()?
        .ok()?;
    if !ran.status.success() {
        return None;
    }
    host_in(&String::from_utf8_lossy(&ran.stdout))
}

fn host_in(settings: &str) -> Option<String> {
    let mut settings = settings
        .lines()
        .filter_map(|line| line.trim().split_once(' '));
    let (_, host) = settings.find(|(name, _)| name.eq_ignore_ascii_case("hostname"))?;
    Some(plain_host(host)).filter(|host| !host.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_host_among_all_settings() {
        let settings = "user git\nhostname GitHub.com.\nport 22\n";
        assert_eq!(host_in(settings).as_deref(), Some("github.com"));
        assert_eq!(host_in("user git\n"), None);
    }
}
