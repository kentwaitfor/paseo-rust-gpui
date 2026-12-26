//! Finds ports for services, and looks whether somebody listens there.

use std::collections::HashSet;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ops::RangeInclusive;
use std::process::Stdio;
use std::time::Duration;

use paseo_core::scripts::{Port, PortSource};
use rustix::process::Pid;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::net::{TcpListener, TcpStream};

use super::child::ProcessGroup;
use super::program;
use crate::adapters::starting::Start;

/// How long a project's own program for ports may take.
const LIMIT: Duration = Duration::from_secs(10);
/// How much it may print, in bytes.
const LONGEST: usize = 1024;
/// How long a service may take to answer.
const PATIENCE: Duration = Duration::from_millis(500);

/// The service that needs a port.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    pub service: &'a str,
    pub workspace: &'a str,
    pub branch: Option<&'a str>,
    pub folder: &'a str,
}

/// The texts are Paseo's, because clients show them.
#[derive(Debug, thiserror::Error)]
pub enum NoPort {
    #[error("Service port script '{program}' failed: {why}")]
    Failed { program: String, why: String },
    #[error("Service port script '{0}' must print exactly one TCP port")]
    NoNumber(String),
    #[error("Service port script '{program}' returned invalid TCP port '{printed}'")]
    NotReal { program: String, printed: String },
    #[error("Service port script '{program}' returned reserved port {port}")]
    Taken { program: String, port: u16 },
    #[error("No available service port in configured range {}-{}", .0.start(), .0.end())]
    NoneInRange(RangeInclusive<u16>),
    #[error(transparent)]
    System(#[from] io::Error),
}

pub async fn find(
    source: &PortSource,
    place: Place<'_>,
    unavailable: &HashSet<Port>,
) -> Result<Port, NoPort> {
    let port = match source {
        PortSource::Program(program) => {
            let printed = ask(program, place).await.map_err(|why| NoPort::Failed {
                program: program.clone(),
                why,
            })?;
            let program = program.clone();
            let printed = printed.trim().to_owned();
            if printed.is_empty() || !printed.bytes().all(|one| one.is_ascii_digit()) {
                return Err(NoPort::NoNumber(program));
            }
            let port = printed.parse::<u16>().ok().filter(|port| *port > 0);
            let port = port.ok_or_else(|| NoPort::NotReal {
                program: program.clone(),
                printed,
            })?;
            if unavailable.contains(&Port(port.into())) {
                return Err(NoPort::Taken { program, port });
            }
            port
        }
        PortSource::Range(range) => free_in(range, unavailable).await?,
        PortSource::Any => {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
            listener.local_addr()?.port()
        }
    };
    Ok(Port(port.into()))
}

/// Looks from a random place on, so that workspaces do not all want the same port.
async fn free_in(range: &RangeInclusive<u16>, unavailable: &HashSet<Port>) -> Result<u16, NoPort> {
    let count = range.clone().count();
    let start = rand::random_range(0..count.max(1));
    for port in range.clone().cycle().skip(start).take(count) {
        let is_taken = unavailable.contains(&Port(port.into()));
        if !is_taken && TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await.is_ok() {
            return Ok(port);
        }
    }
    Err(NoPort::NoneInRange(range.clone()))
}

/// Runs the project's own program and returns what it printed.
async fn ask(program: &str, place: Place<'_>) -> Result<String, String> {
    let branch = place.branch.unwrap_or_default();
    let arguments = [place.service, place.workspace, branch, place.folder];
    let mut child = program::command(program)
        .args(arguments)
        .current_dir(place.folder)
        .env("PASEO_SCRIPTNAME", place.service)
        .env("PASEO_WORKSPACE_ID", place.workspace)
        .env("PASEO_BRANCH_NAME", branch)
        .env("PASEO_WORKTREE_PATH", place.folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .start()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => format!("spawn {program} ENOENT"),
            io::ErrorKind::PermissionDenied => format!("spawn {program} EACCES"),
            _ => error.to_string(),
        })?;
    let leader = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
    let group = leader.map(ProcessGroup::new);
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let done = async {
        let (printed, said) =
            tokio::try_join!(up_to_limit("stdout", stdout), up_to_limit("stderr", stderr))?;
        let status = child.wait().await.map_err(|error| error.to_string())?;
        if status.success() {
            return Ok(printed);
        }
        Err(format!(
            "Command failed: {program} {}\n{said}",
            arguments.join(" ")
        ))
    };
    let done = tokio::time::timeout(LIMIT, done).await;
    let done = done.unwrap_or_else(|_| {
        let arguments = arguments.join(" ");
        Err(format!("Command failed: {program} {arguments}\n"))
    });
    if done.is_err()
        && let Some(group) = group
    {
        group.kill();
    }
    done
}

async fn up_to_limit(name: &str, from: Option<impl AsyncRead + Unpin>) -> Result<String, String> {
    let mut bytes = vec![];
    if let Some(from) = from {
        let mut from = from.take(LONGEST as u64 + 1);
        let read = from.read_to_end(&mut bytes).await;
        read.map_err(|error| error.to_string())?;
    }
    if bytes.len() > LONGEST {
        return Err(format!("{name} maxBuffer length exceeded"));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Whether somebody listens on the port on this computer.
pub async fn listens(port: Port) -> bool {
    let Some(port) = port.real() else {
        return false;
    };
    let reach = async |address: IpAddr| {
        let connected = tokio::time::timeout(PATIENCE, TcpStream::connect((address, port))).await;
        matches!(connected, Ok(Ok(_)))
    };
    let (first, second) = tokio::join!(
        reach(Ipv4Addr::LOCALHOST.into()),
        reach(Ipv6Addr::LOCALHOST.into())
    );
    first || second
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use tokio::net::TcpSocket;

    use super::*;
    use crate::adapters::files::{TestFolder, real_path};

    fn port_of(listener: &TcpListener) -> u16 {
        listener.local_addr().unwrap().port()
    }

    async fn ask_program(text: &str, unavailable: &[i64]) -> Result<Port, String> {
        let folder = TestFolder::new();
        let program = folder.0.join("port");
        fs::write(&program, format!("#!/bin/sh\n{text}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        // The shell follows links before it says where it is.
        let real = real_path(folder.0.to_str().unwrap());
        let place = Place {
            service: "web",
            workspace: "w1",
            branch: Some("main"),
            folder: &real,
        };
        // The folder has another name each time.
        let source = PortSource::Program("./port".into());
        let unavailable = unavailable.iter().map(|port| Port(*port)).collect();
        loop {
            let found = find(&source, place, &unavailable).await;
            let found = found.map_err(|error| error.to_string().replace(place.folder, "FOLDER"));
            // A program that another test starts can hold the new file open for a moment, and Linux then refuses to run
            // it. Nobody writes to it any more, so this ends.
            match found {
                Err(why) if why.contains("(os error 26)") => tokio::task::yield_now().await,
                found => return found,
            }
        }
    }

    #[tokio::test]
    async fn a_program_of_the_project_can_choose() {
        let same = "[ \"$1-$2-$3-$4\" = \"$PASEO_SCRIPTNAME-$PASEO_WORKSPACE_ID-$PASEO_BRANCH_NAME-$PASEO_WORKTREE_PATH\" ] && [ \"$1$2$3\" = webw1main ] && [ \"$4\" = \"$PWD\" ] && echo 4711";
        assert_eq!(ask_program(same, &[]).await, Ok(Port(4711)));
        for (text, expected) in [
            ("echo 4711", "returned reserved port 4711"),
            ("echo 70000", "returned invalid TCP port '70000'"),
            ("echo 0", "returned invalid TCP port '0'"),
            ("echo 1 2", "must print exactly one TCP port"),
            (":", "must print exactly one TCP port"),
            (
                "echo no >&2; exit 3",
                "failed: Command failed: ./port web w1 main FOLDER\nno\n",
            ),
            ("yes", "failed: stdout maxBuffer length exceeded"),
        ] {
            let error = ask_program(text, &[4711]).await.unwrap_err();
            assert_eq!(error, format!("Service port script './port' {expected}"));
        }
    }

    #[tokio::test]
    async fn finds_what_is_free() {
        let place = Place {
            service: "web",
            workspace: "w1",
            branch: None,
            folder: "/",
        };
        let any = find(&PortSource::Any, place, &HashSet::new()).await;
        assert!(any.unwrap().real().is_some());
        let taken = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let taken = (port_of(&taken), taken).0;
        let range = PortSource::Range(taken..=taken);
        let reserved = HashSet::from([Port(taken.into())]);
        let none = find(&range, place, &reserved).await.unwrap_err();
        assert_eq!(
            none.to_string(),
            format!("No available service port in configured range {taken}-{taken}")
        );
    }

    /// A port on both addresses of this computer, or only on the first where there is no IPv6.
    fn held_port() -> (TcpSocket, Option<TcpSocket>) {
        loop {
            let first = TcpSocket::new_v4().unwrap();
            first.bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
            let port = first.local_addr().unwrap().port();
            let Ok(second) = TcpSocket::new_v6() else {
                return (first, None);
            };
            match second.bind((Ipv6Addr::LOCALHOST, port).into()) {
                Ok(()) => return (first, Some(second)),
                Err(error) if error.kind() == io::ErrorKind::AddrInUse => {}
                Err(_) => return (first, None),
            }
        }
    }

    #[tokio::test]
    async fn sees_whether_a_service_listens() {
        // Both sockets keep the port, so that no other test can listen on it. Until it is told to
        // listen, nobody gets through to the first.
        let (service, _other) = held_port();
        let port = Port(service.local_addr().unwrap().port().into());
        assert!(!listens(port).await);
        let _listener = service.listen(1).unwrap();
        assert!(listens(port).await);
        assert!(!listens(Port(70_000)).await);
    }
}
