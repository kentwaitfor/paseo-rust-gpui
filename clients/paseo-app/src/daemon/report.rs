//! What a report about the app says of the daemons that it knows.

use std::rc::Rc;
use std::time::Duration;

use gpui::{AsyncApp, Entity, Task, WeakEntity};
use paseo_client::Failure;
use paseo_client::connection::State;
use paseo_client::directory::Progress;
use paseo_client::hello::ServerInfo;
use paseo_diagnostics::{
    Answer, App, Connection, Directory, Host, Link, Probe, Reach, Report, Secrets, Server, Way,
};
use paseo_help_view::{Collect, Diagnostics, HostVersion, Stage, Version};
use paseo_hosts::ServerId;
use paseo_network::{Client, Status};
use paseo_protocol::DiagnosticsRequest;

use super::Daemons;
use crate::hosts::now;

/// How long a daemon has to answer when the report measures it.
const PATIENCE: Duration = Duration::from_secs(5);

const PLATFORM: &str = if cfg!(target_family = "wasm") {
    "web"
} else {
    std::env::consts::OS
};
const IS_DESKTOP: bool = !cfg!(any(target_family = "wasm", target_os = "ios"));

/// The report goes to the sheet that asks for it, and nowhere else.
pub(crate) fn collect(daemons: &Entity<Daemons>) -> Collect {
    let daemons = daemons.downgrade();
    Rc::new(move |sheet, cx| -> Task<()> {
        let daemons = daemons.clone();
        cx.spawn(async move |cx| {
            // The sheet may be closed before the end.
            let _ = run(&daemons, &sheet, cx).await;
        })
    })
}

async fn run(
    daemons: &WeakEntity<Daemons>,
    sheet: &WeakEntity<Diagnostics>,
    cx: &mut AsyncApp,
) -> gpui::Result<()> {
    let tell = |id: &str, label: &str, stage, cx: &mut AsyncApp| {
        sheet.update(cx, |sheet, cx| {
            sheet.progress(id, label.to_owned(), stage, cx);
        })
    };
    let hosts = daemons.read_with(cx, |daemons, cx| {
        let hosts = daemons.hosts.read(cx).all().iter();
        let hosts = hosts.map(|host| (host.server_id().clone(), host.label().to_owned()));
        hosts.collect::<Vec<_>>()
    })?;
    tell("client", "Client", Stage::Running, cx)?;
    let mut report = Report::new(&App {
        time: &now(),
        version: env!("CARGO_PKG_VERSION"),
        platform: PLATFORM,
        is_desktop: IS_DESKTOP,
        hosts: hosts.len(),
    });
    tell("client", "Client", Stage::Done, cx)?;
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    {
        tell("desktop", "Desktop", Stage::Running, cx)?;
        let lines = crate::log::tail().map_err(|why| why.to_string());
        let stage = if lines.is_ok() {
            Stage::Done
        } else {
            Stage::Failed
        };
        report.app_log(lines.as_deref().map_err(String::as_str));
        tell("desktop", "Desktop", stage, cx)?;
    }
    for (host, label) in &hosts {
        let id = format!("host:{}", host.as_str());
        tell(&id, label, Stage::Running, cx)?;
        let client =
            daemons.read_with(cx, |daemons, cx| daemons.describe(host, &mut report, cx))?;
        let stage = match client {
            Some(client) => question(&client, label, &mut report).await,
            None => {
                report.answer(label, &Answer::NotConnected);
                Stage::Done
            }
        };
        tell(&id, label, stage, cx)?;
    }
    let secrets: Secrets = daemons.read_with(cx, |daemons, cx| {
        daemons.hosts.read(cx).secrets().into_iter().collect()
    })?;
    sheet.update(cx, |sheet, cx| sheet.finish(report.finish(&secrets), cx))
}

/// Asks a daemon that is connected.
async fn question(client: &Client, label: &str, report: &mut Report) -> Stage {
    match ask(client, label, report).await {
        Ok(()) => Stage::Done,
        Err(failure) => {
            report.answer(label, &Answer::Failed(&failure.to_string()));
            Stage::Failed
        }
    }
}

async fn ask(client: &Client, label: &str, report: &mut Report) -> Result<(), Failure> {
    let server = client.status().server;
    report.server(server.as_deref().map(described).as_ref());
    let trip = client.measure(PATIENCE).await?;
    report.answer(label, &Answer::Latency(milliseconds(trip)));
    if server.is_some_and(|server| server.can("daemonDiagnostics")) {
        let answer = client.ask(DiagnosticsRequest {
            r#type: Default::default(),
            request_id: String::new(),
        });
        let answer = answer.await?;
        report.answer(label, &Answer::Daemon(&answer.payload.diagnostic));
    } else {
        report.answer(label, &Answer::Unsupported);
    }
    Ok(())
}

fn described(server: &ServerInfo) -> Server<'_> {
    let features = server.all.get("features").and_then(|it| it.as_object());
    let features = features.into_iter().flat_map(|features| features.keys());
    Server {
        id: &server.server_id,
        hostname: server.hostname.as_deref(),
        version: server.version.as_deref(),
        is_managed_by_desktop: server.all.get("desktopManaged").and_then(|it| it.as_bool()),
        features: features.map(String::as_str).collect(),
    }
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.
}

/// How far the app came with a daemon, and what went wrong.
fn reach(status: &Status) -> (Reach, Option<&str>) {
    match &status.state {
        _ if status.is_awaited() => (Reach::Connecting, None),
        State::Connected => (Reach::Online, None),
        State::Idle | State::Connecting { .. } => (Reach::Connecting, None),
        State::Closed => (Reach::Offline, None),
        State::Disconnected { reason, .. } => {
            let reason = reason.as_deref().or(status.last_error.as_deref());
            match reason {
                None | Some("client_closed") => (Reach::Offline, None),
                Some(reason) => (Reach::Error, Some(reason)),
            }
        }
    }
}

fn probe(status: &Status) -> Probe {
    match (reach(status).0, status.round_trip) {
        (Reach::Online, Some(trip)) => Probe::Available(milliseconds(trip)),
        (Reach::Connecting, _) if status.is_awaited() => Probe::Unavailable,
        (Reach::Online | Reach::Connecting, _) => Probe::Pending,
        (Reach::Offline | Reach::Error, _) => Probe::Unavailable,
    }
}

/// `had` is whether there is something from before.
const fn directory(progress: &Progress, had: bool) -> Directory {
    match (progress, had) {
        (Progress::Waiting, _) => Directory::Idle,
        (Progress::Loading, false) => Directory::Loading,
        (Progress::Loading, true) => Directory::LoadingAgain,
        (Progress::Ready, _) => Directory::Ready,
        (Progress::Failed(_), false) => Directory::Failed,
        (Progress::Failed(_), true) => Directory::FailedAgain,
    }
}

impl Daemons {
    /// The versions of all known daemons, for the menu for help.
    pub(crate) fn versions(&self, cx: &gpui::App) -> Vec<HostVersion> {
        let hosts = self.hosts.read(cx).all().iter().map(|host| {
            let status = self
                .link_to(host.server_id(), cx)
                .map(|link| link.client.status());
            let status = status.filter(|status| status.state == State::Connected);
            let version = status.map(|status| status.server.as_ref()?.version.clone());
            HostVersion {
                id: host.server_id().as_str().to_owned(),
                label: host.label().to_owned().into(),
                version: match version {
                    None => Version::Offline,
                    Some(None) => Version::Unknown,
                    Some(Some(version)) => Version::Known(version),
                },
            }
        });
        hosts.collect()
    }

    /// Writes down what the app knows of a host. Returns its client if it is connected.
    fn describe(&self, id: &ServerId, report: &mut Report, cx: &gpui::App) -> Option<Client> {
        // It may have been removed in the meantime.
        let hosts = self.hosts.read(cx);
        let host = hosts.find(id.as_str())?;
        let link = self.link_to(id, cx);
        let status = link.map(|link| link.client.status());
        let known = link.map(|link| link.client.known_directory());
        let connections = host.connections().iter().map(|way| {
            // The nearest daemon can have another name for the same place.
            let is_active =
                link.is_some_and(|link| link.connection == *way || host.connections().len() == 1);
            let probe = status.as_ref().filter(|_| is_active).map(probe);
            Connection {
                way: way_of(way),
                is_active,
                probe: probe.unwrap_or(Probe::Unknown),
            }
        });
        let unread = hosts.unread_ways(id).map(|kind| Connection {
            way: Way::read(kind),
            is_active: false,
            probe: Probe::Unknown,
        });
        let described = link.zip(status.as_ref()).zip(known.as_ref());
        let described = described.map(|((link, status), known)| {
            let (reach, error) = reach(status);
            let has_agents = known.agents.iter().next().is_some();
            Link {
                reach,
                active: Some(way_of(&link.connection)),
                online: link.online.as_deref(),
                error,
                directory: directory(&known.agents_progress, has_agents),
            }
        });
        report.host(&Host {
            id: id.as_str(),
            label: host.label(),
            link: described,
            connections: connections.chain(unread).collect(),
        });
        let is_connected = status.is_some_and(|status| status.state == State::Connected);
        link.filter(|_| is_connected)
            .map(|link| link.client.clone())
    }
}

/// What the report calls a kept connection.
fn way_of(connection: &paseo_hosts::Connection) -> Way {
    match connection {
        paseo_hosts::Connection::Tcp(_) => Way::Direct,
        paseo_hosts::Connection::Socket(_) => Way::Socket,
        paseo_hosts::Connection::Relay(_) => Way::Relay,
        // As in Paseo, whose report has no word for it.
        paseo_hosts::Connection::Ssh(_) => Way::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use paseo_client::hello::Rejection;
    use paseo_settings_view::Reach as Known;

    use super::super::reach_of;
    use super::*;

    fn status(state: State, last_error: Option<&str>) -> Status {
        Status {
            state,
            server: None,
            last_error: last_error.map(str::to_owned),
            rejection: None,
            round_trip: None,
            was_reached: true,
        }
    }

    fn down(reason: Option<&str>) -> State {
        State::Disconnected {
            reason: reason.map(str::to_owned),
            retry_at: None,
        }
    }

    #[test]
    fn only_a_reason_makes_it_an_error() {
        let ended = status(down(None), None);
        assert_eq!(reach(&ended), (Reach::Offline, None));
        let closed = status(down(Some("client_closed")), Some("x"));
        assert_eq!(reach(&closed), (Reach::Offline, None));
        let failed = status(down(None), Some("Refused"));
        assert_eq!(reach(&failed), (Reach::Error, Some("Refused")));
        // What went wrong before no longer matters.
        let back = status(State::Connected, Some("Refused"));
        assert_eq!(reach(&back), (Reach::Online, None));
    }

    #[test]
    fn a_daemon_that_never_answered_is_awaited() {
        let mut status = Status {
            was_reached: false,
            ..status(down(None), Some("Refused"))
        };
        assert_eq!(reach(&status), (Reach::Connecting, None));
        assert_eq!(probe(&status), Probe::Unavailable);
        assert_eq!(reach_of(&status), Known::Connecting);
        // One that answered and wants another version of the app is not.
        status.rejection = Some(Rejection {
            reason: "protocol_version".into(),
            message: None,
            accepts: vec![],
        });
        assert_eq!(reach(&status), (Reach::Error, Some("Refused")));
        assert_eq!(reach_of(&status), Known::Offline);
    }
}
