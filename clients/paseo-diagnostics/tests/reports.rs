//! Writes the reports that `compare/record-diagnostics.mjs` took from the original.

use paseo_diagnostics::{
    Answer, App, Connection, Directory, Host, Link, Probe, Reach, Report, Secrets, Server, Way,
};
use serde_json::Value;

fn link(snapshot: &Value) -> Link<'_> {
    Link {
        reach: match snapshot["connectionStatus"].as_str().unwrap() {
            "connecting" => Reach::Connecting,
            "online" => Reach::Online,
            "offline" => Reach::Offline,
            _ => Reach::Error,
        },
        active: snapshot["activeConnection"]["type"].as_str().map(Way::read),
        online: snapshot["lastOnlineAt"].as_str(),
        error: snapshot["lastError"].as_str(),
        directory: match snapshot["agentDirectoryStatus"].as_str().unwrap() {
            "idle" => Directory::Idle,
            "initial_loading" => Directory::Loading,
            "revalidating" => Directory::LoadingAgain,
            "ready" => Directory::Ready,
            "error_before_first_success" => Directory::Failed,
            _ => Directory::FailedAgain,
        },
    }
}

fn connections(host: &Value) -> Vec<Connection> {
    let (profile, snapshot) = (&host["profile"], &host["snapshot"]);
    let probes = snapshot["probes"].as_array();
    let probe = |id: &Value| {
        // The later one counts if two have the same ID.
        let mut probes = probes.into_iter().flatten().rev();
        let Some(probe) = probes.find(|probe| probe[0] == *id) else {
            return Probe::Unknown;
        };
        match probe[1]["status"].as_str().unwrap() {
            "pending" => Probe::Pending,
            "unavailable" => Probe::Unavailable,
            _ => Probe::Available(probe[1]["latencyMs"].as_f64().unwrap()),
        }
    };
    let all = profile["connections"].as_array().unwrap().iter();
    let connections = all.map(|connection| Connection {
        way: Way::read(connection["type"].as_str().unwrap()),
        is_active: snapshot["activeConnectionId"] == connection["id"],
        probe: probe(&connection["id"]),
    });
    connections.collect()
}

fn secrets(hosts: &[Value]) -> Secrets {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let of_connection = |connection: &Value| {
        let names: &[&str] = match connection["type"].as_str().unwrap() {
            "directTcp" => &["id", "endpoint"],
            "relay" => &["id", "relayEndpoint", "daemonPublicKeyB64", "routeId"],
            "directSocket" | "directPipe" => &["id", "path"],
            _ => &["id"],
        };
        let texts = names.iter().filter_map(|name| text(&connection[*name]));
        texts.collect::<Vec<_>>()
    };
    let of_host = |host: &Value| {
        let profile = &host["profile"];
        let connections = profile["connections"].as_array().unwrap().iter();
        let password = text(&profile["password"]).into_iter();
        password
            .chain(connections.flat_map(of_connection))
            .collect::<Vec<_>>()
    };
    hosts.iter().flat_map(of_host).collect()
}

fn server(info: &Value) -> Server<'_> {
    let features = info["features"].as_object().into_iter().flatten();
    Server {
        id: info["serverId"].as_str().unwrap(),
        hostname: info["hostname"].as_str(),
        version: info["version"].as_str(),
        is_managed_by_desktop: info["desktopManaged"].as_bool(),
        features: features.map(|(name, _)| &**name).collect(),
    }
}

#[test]
fn it_writes_what_the_original_writes() {
    let mut count = 0;
    for (place, story) in include_str!("original-reports.jsonl").lines().enumerate() {
        let story: Value = serde_json::from_str(story).unwrap();
        let header = &story["header"];
        let hosts = story["hosts"].as_array().unwrap();
        let mut report = Report::new(&App {
            time: story["time"].as_str().unwrap(),
            version: header["appVersion"].as_str().unwrap(),
            platform: header["platform"].as_str().unwrap(),
            is_desktop: header["isDesktopApp"].as_bool().unwrap(),
            hosts: hosts.len(),
        });
        for host in hosts {
            report.host(&Host {
                id: host["profile"]["serverId"].as_str().unwrap(),
                label: host["profile"]["label"].as_str().unwrap(),
                link: (!host["snapshot"].is_null()).then(|| link(&host["snapshot"])),
                connections: connections(host),
            });
        }
        let info = &story["info"];
        report.server((!info.is_null()).then(|| server(info)).as_ref());
        report.answer("box", &Answer::Daemon(story["text"].as_str().unwrap()));
        let report = report.finish(&secrets(hosts));
        assert_eq!(report, story["report"].as_str().unwrap(), "story {place}");
        count += 1;
    }
    assert_eq!(count, 150);
}

#[test]
fn it_tells_what_asking_a_host_brought() {
    let mut report = Report::default();
    for answer in [
        Answer::NotConnected,
        Answer::Latency(7.5),
        Answer::Unsupported,
        Answer::Failed("Latency measurement timed out (5000ms)"),
        Answer::Daemon("Paseo diagnostics\n  Token: made up"),
    ] {
        report.answer("box", &answer);
    }
    let wanted = "Host diagnostics: box\n  Status: host is not connected\n\n\
        Host latency: box\n  Active RTT: 8ms\n\n\
        Daemon diagnostics: box\n  Status: unsupported by this daemon\n\n\
        Host diagnostics: box\n  Error: Latency measurement timed out (5000ms)\n\n\
        Paseo diagnostics\n  Token: [redacted] up";
    assert_eq!(report.finish(&Secrets::default()), wanted);
}

#[test]
fn kept_secrets_do_not_show() {
    let secrets: Secrets = ["made-up", "", " "]
        .map(str::to_owned)
        .into_iter()
        .collect();
    assert_eq!(format!("{secrets:?}"), "Secrets(1 hidden)");
}

/// As `formatLogTailSection` of Paseo writes it.
#[test]
fn the_log_of_the_app_is_a_part_of_its_own() {
    let part = |lines| {
        let mut report = Report::default();
        report.app_log(lines);
        report.finish(&std::iter::empty::<String>().collect())
    };
    let title = "Desktop app log tail";
    assert_eq!(part(Ok("one\ntwo")), format!("{title}\n  one\n  two"));
    assert_eq!(part(Ok("")), format!("{title}\n  No log lines found"));
    assert_eq!(part(Err("denied")), format!("{title}\n  Error: denied"));
}
