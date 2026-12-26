//! The user's own `ssh`, which passes bytes on to a daemon on another machine.
//!
//! Keys, passphrases and known machines are its business and that of the user's settings for it. The
//! app knows none of them.

use std::ffi::OsStr;
use std::io::{self, ErrorKind};
use std::pin::Pin;
use std::process::Stdio;
use std::task::{Context, Poll};
use std::time::Duration;

use paseo_client::address::Ssh;
use paseo_shell_environment::{System, Variables, for_others};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, Join, ReadBuf, join};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::oneshot;
use tokio::time::timeout;

/// How much is kept of what it writes about itself.
const LONGEST: usize = 8192;
/// How long it has to end by itself, once nobody uses it.
const PATIENCE: Duration = Duration::from_secs(2);

/// Everything that goes in comes out at the daemon. Dropping it ends the program.
pub(crate) struct Tunnel {
    pipes: Join<ChildStdout, ChildStdin>,
    _used: oneshot::Sender<()>,
}

/// How the program ended.
pub(crate) struct End(oneshot::Receiver<Option<String>>);

impl End {
    /// Why it failed, in its own words. Call it when nothing comes out any more.
    pub async fn detail(self) -> Option<String> {
        timeout(PATIENCE * 2, self.0).await.ok()?.ok()?
    }
}

/// `program` is a path, or a name in the PATH.
pub(crate) fn start(program: impl AsRef<OsStr>, way: &Ssh) -> Result<(Tunnel, End), String> {
    let program = program.as_ref();
    let mut command = Command::new(program);
    clean(&mut command);
    let mut child = command
        .args(way.arguments())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| describe(program, &error))?;
    let pipes = child.stdout.take().zip(child.stdin.take());
    let (stdout, stdin) = pipes.expect("they are pipes");
    let stderr = child.stderr.take().expect("it is a pipe");
    let (used, unused) = oneshot::channel();
    let (tell, end) = oneshot::channel();
    tokio::spawn(async move {
        // Nobody may want to know.
        let _ = tell.send(watch(child, stderr, unused).await);
    });
    let tunnel = Tunnel {
        pipes: join(stdout, stdin),
        _used: used,
    };
    Ok((tunnel, End(end)))
}

/// As Paseo's runtime says it.
fn describe(program: &OsStr, error: &io::Error) -> String {
    let program = program.display();
    match error.kind() {
        ErrorKind::NotFound => format!("spawn {program} ENOENT"),
        ErrorKind::PermissionDenied => format!("spawn {program} EACCES"),
        _ => format!("spawn {program}: {error}"),
    }
}

/// Takes away what is only for the app itself.
fn clean(command: &mut Command) {
    let own = std::env::vars_os().filter_map(|(name, value)| {
        let texts = (name.into_string(), value.into_string());
        texts.0.ok().zip(texts.1.ok())
    });
    let own: Variables = own.collect();
    let system = if cfg!(target_os = "linux") {
        System::Linux
    } else {
        System::MacOs
    };
    let clean = for_others(&own, system);
    for (name, value) in &own {
        match clean.get(name) {
            Some(kept) if kept == value => {}
            Some(other) => _ = command.env(name, other),
            None => _ = command.env_remove(name),
        }
    }
}

/// Waits for the end of the program. When its tunnel is gone, it reads the end of its input and stops
/// by itself, or it is stopped.
async fn watch(
    mut child: Child,
    mut stderr: ChildStderr,
    unused: oneshot::Receiver<()>,
) -> Option<String> {
    let mut written = vec![];
    let read = async {
        let mut piece = [0; 1024];
        while let Ok(size @ 1..) = stderr.read(&mut piece).await {
            written.extend(&piece[..size]);
            let too_many = written.len().saturating_sub(LONGEST);
            written.drain(..too_many);
        }
    };
    let ended = async {
        tokio::select! {
            status = child.wait() => return status.ok(),
            _ = unused => {}
        }
        if let Ok(status) = timeout(PATIENCE, child.wait()).await {
            return status.ok();
        }
        let _ = child.kill().await;
        None
    };
    let (mut read, mut ended) = (std::pin::pin!(read), std::pin::pin!(ended));
    let status = tokio::select! {
        status = &mut ended => {
            // Something that it started can keep its output open.
            let _ = timeout(PATIENCE, read).await;
            status
        }
        () = &mut read => ended.await,
    };
    let written = String::from_utf8_lossy(&written).trim().to_owned();
    if !written.is_empty() {
        return Some(written);
    }
    let status = status.filter(|status| !status.success())?;
    Some(match status.code() {
        Some(code) => format!("ssh exited with code {code}"),
        None => format!("ssh exited with {status}"),
    })
}

impl AsyncRead for Tunnel {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipes).poll_read(cx, into)
    }
}

impl AsyncWrite for Tunnel {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.pipes).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipes).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipes).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::num::NonZeroU16;
    use std::path::PathBuf;

    use tokio::io::AsyncWriteExt;

    use super::*;

    /// A program that takes the place of `ssh`. No test starts the real one.
    struct StandIn(PathBuf);

    impl StandIn {
        fn new(script: &str) -> Self {
            let name = format!("paseo-ssh-{}", uuid::Uuid::new_v4());
            let path = std::env::temp_dir().join(name);
            // Another test may start a program meanwhile, which holds the files that are open here for a moment. Linux
            // does not start a file that somebody can still write to, so a program of its own writes it.
            let written = std::process::Command::new("/bin/sh")
                .args([
                    "-c",
                    "printf '#!/bin/sh\\n%s\\n' \"$1\" >\"$0\" && chmod 700 \"$0\"",
                ])
                .args([path.as_os_str(), script.as_ref()])
                .status();
            assert!(written.unwrap().success());
            Self(path)
        }

        fn start(&self) -> (Tunnel, End) {
            start(&self.0, &way()).unwrap()
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn way() -> Ssh {
        Ssh::new("me@box", None, NonZeroU16::new(6869).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn bytes_go_through_it() {
        let ssh = StandIn::new("echo \"$@\"; exec cat");
        let (mut tunnel, _) = ssh.start();
        let told = format!("{}\n", way().arguments().join(" "));
        let mut read = vec![0; told.len()];
        tunnel.read_exact(&mut read).await.unwrap();
        assert_eq!(String::from_utf8(read).unwrap(), told);
        tunnel.write_all(b"there and back").await.unwrap();
        let mut back = [0; 14];
        tunnel.read_exact(&mut back).await.unwrap();
        assert_eq!(&back, b"there and back");
    }

    #[tokio::test]
    async fn it_tells_why_it_failed() {
        for (script, expected) in [
            (
                "echo ' Permission denied. ' >&2; exit 255",
                Some("Permission denied."),
            ),
            ("exit 3", Some("ssh exited with code 3")),
            ("exit 0", None),
        ] {
            let ssh = StandIn::new(script);
            let (mut tunnel, end) = ssh.start();
            let mut rest = vec![];
            tunnel.read_to_end(&mut rest).await.unwrap();
            assert_eq!(end.detail().await.as_deref(), expected, "{script}");
        }
        let missing = start("/nowhere/ssh", &way()).map(|_| ()).unwrap_err();
        assert_eq!(missing, "spawn /nowhere/ssh ENOENT");
    }

    #[tokio::test]
    async fn only_the_end_of_much_text_is_kept() {
        let ssh = StandIn::new("head -c 20000 /dev/zero | tr '\\0' a >&2; echo end >&2; exit 1");
        let (tunnel, end) = ssh.start();
        let detail = end.detail().await.unwrap();
        drop(tunnel);
        assert_eq!(detail.len(), LONGEST - 1);
        assert!(detail.ends_with("aend"));
    }

    #[tokio::test]
    async fn it_ends_with_its_tunnel() {
        // The one ends with its input. The other does not care.
        for script in ["exec cat", "exec sleep 60"] {
            let ssh = StandIn::new(&format!("echo $$; {script}"));
            let (mut tunnel, end) = ssh.start();
            let mut id = [0; 32];
            let size = tunnel.read(&mut id).await.unwrap();
            let id = String::from_utf8_lossy(&id[..size]).trim().to_owned();
            let is_there = || {
                let found = std::process::Command::new("ps").args(["-p", &id]).output();
                found.unwrap().status.success()
            };
            assert!(is_there());
            drop(tunnel);
            let _ = end.detail().await;
            assert!(!is_there(), "{script}");
        }
    }
}
