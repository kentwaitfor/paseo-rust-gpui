//! How the list of clients shows a client. Names come from the client itself, so they are cleaned.

use std::net::IpAddr;

use paseo_protocol::{
    DaemonSessionIpSource, DaemonSessionSummary, DaemonSessionTransport as Transport,
    WSClientType as Kind,
};

use super::sessions::{Proof, Session, Visit};

/// The clients that `reader` sees: itself first, then those that are connected, the oldest first.
/// Programs that come and go, such as the command line, are only there if it asks for them.
pub fn clients<'a>(
    all: impl IntoIterator<Item = &'a Session>,
    reader: &str,
    programs: bool,
) -> Vec<DaemonSessionSummary> {
    let mut clients: Vec<_> = all
        .into_iter()
        .map(|session| client(session, session.id == reader))
        .filter(|client| {
            let program = matches!(client.client_type, Kind::Cli | Kind::Mcp);
            programs || client.is_current_session || !program
        })
        .collect();
    clients.sort_by(|a, b| {
        let place = |one: &DaemonSessionSummary| (!one.is_current_session, one.socket_count == 0);
        (place(a), &a.connected_at).cmp(&(place(b), &b.connected_at))
    });
    clients
}

fn client(session: &Session, current: bool) -> DaemonSessionSummary {
    let (visit, connections) = session.seen();
    let transport = match visit.address {
        _ if visit.over_relay => Transport::Relay,
        _ if session.is_local() => Transport::LocalIpc,
        Some(address) if address.to_canonical().is_loopback() => Transport::Local,
        Some(_) => Transport::Direct,
        None => Transport::LocalIpc,
    };
    let address = visit.address.map(|address| IpAddr::to_canonical(&address));
    let proof = match visit.proof {
        Proof::OwnerSocket => "local_credential",
        Proof::Header => "header_bearer",
        Proof::Hello => "password",
        Proof::None => "unprotected",
    };
    let device = Device::of(&visit);
    DaemonSessionSummary {
        session_id: session.id.clone(),
        device_key: Some(format!("client:owner:{}", session.client)),
        principal_id: "owner".into(),
        is_current_session: current,
        name: device.name,
        platform: device.platform,
        client_type: visit.kind,
        app_kind: Some(device.app),
        os_name: Some(device.system),
        os_version: Some(device.system_version),
        device_model: Some(device.model),
        browser_name: Some(device.browser),
        app_version: clean(visit.app_version.as_deref(), 64),
        transport,
        ip_source: Some(address.map(|_| DaemonSessionIpSource::Direct)),
        remote_ip: Some(address.map(|address| address.to_string())),
        auth_method: Some(Some(proof.into())),
        via_session_id: None,
        serves_host_link: None,
        permissions: visit.rights.list().to_vec(),
        connected_at: session.since.clone(),
        socket_count: i64::try_from(connections).unwrap_or(i64::MAX),
    }
}

#[derive(Debug, Default, PartialEq)]
struct Device {
    name: Option<String>,
    platform: Option<String>,
    app: Option<String>,
    system: Option<String>,
    system_version: Option<String>,
    model: Option<String>,
    browser: Option<String>,
}

impl Device {
    /// What the client says about itself comes first. Browsers that say nothing are known by their
    /// `User-Agent`.
    fn of(visit: &Visit) -> Self {
        let mut device = match &visit.info {
            None => Self::default(),
            Some(info) => Self {
                name: clean(info.name.as_deref(), 128),
                platform: info.platform.and_then(|platform| {
                    let name = serde_json::to_value(platform).ok()?;
                    name.as_str().map(str::to_owned)
                }),
                app: clean(info.app_kind.as_deref(), 32),
                system: clean(info.os_name.as_deref(), 48),
                system_version: clean(info.os_version.as_deref(), 48),
                model: clean(info.device_model.as_deref(), 96),
                browser: clean(info.browser_name.as_deref(), 48),
            },
        };
        let agent = visit.user_agent.as_deref().unwrap_or_default();
        let (platform, system) = system(agent).unzip();
        if agent.contains("Electron/") {
            // Older desktop apps do not say what they are.
            device.app.get_or_insert_with(|| "desktop".into());
            device.platform = device.platform.or(platform.map(str::to_owned));
            device.system = device.system.or(system.map(str::to_owned));
        } else if visit.kind == Kind::Browser && !agent.is_empty() {
            let browser = browser(agent);
            device.app.get_or_insert_with(|| "web".into());
            device.browser = device.browser.or(browser.map(str::to_owned));
            device.system = device.system.or(system.map(str::to_owned));
            if let (None, Some(browser)) = (&device.name, browser) {
                device.name = Some(match &device.system {
                    Some(system) => format!("{browser} on {system}"),
                    None => browser.into(),
                });
            }
        }
        let app = match visit.kind {
            Kind::Hub => Some("hub"),
            Kind::Cli => Some("cli"),
            Kind::Mcp => Some("mcp"),
            Kind::Browser | Kind::Mobile => None,
        };
        if visit.kind == Kind::Hub {
            device.name.get_or_insert_with(|| "Paseo Hub".into());
        }
        device.app = device.app.or(app.map(str::to_owned));
        device
    }
}

fn browser(agent: &str) -> Option<&'static str> {
    const NAMES: [(&str, &[&str]); 5] = [
        ("Edge", &["Edg/", "EdgA/", "EdgiOS/"]),
        ("Opera", &["OPR/"]),
        ("Firefox", &["Firefox/", "FxiOS/"]),
        ("Chrome", &["Chrome/", "CriOS/"]),
        ("Safari", &["Safari/"]),
    ];
    first(agent, &NAMES)
}

/// The platform and the name of the operating system.
fn system(agent: &str) -> Option<(&'static str, &'static str)> {
    const NAMES: [((&str, &str), &[&str]); 6] = [
        (("ios", "iOS"), &["iPhone", "iPad", "iPod"]),
        (("android", "Android"), &["Android"]),
        (("web", "ChromeOS"), &["CrOS"]),
        (("windows", "Windows"), &["Windows NT", "Win64", "WOW64"]),
        (("macos", "macOS"), &["Macintosh", "Mac OS X"]),
        (("linux", "Linux"), &["Linux", "X11"]),
    ];
    first(agent, &NAMES)
}

fn first<T: Copy>(agent: &str, names: &[(T, &[&str])]) -> Option<T> {
    let mut names = names.iter();
    let found = names.find(|(_, signs)| signs.iter().any(|sign| agent.contains(sign)));
    found.map(|(name, _)| *name)
}

/// On one line, without marks that turn the direction of the text around, and not too long.
fn clean(text: Option<&str>, limit: usize) -> Option<String> {
    let turns = |c: char| {
        matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            || matches!(c, '\u{200e}' | '\u{200f}' | '\u{61c}')
    };
    let space = |c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}');
    let kept: String = text?
        .chars()
        .filter(|c| !turns(*c) && (space(*c) || !c.is_ascii_control()))
        .collect();
    let words: Vec<_> = kept.split(space).filter(|word| !word.is_empty()).collect();
    let text = words.join(" ");
    let mut room = limit;
    // Paseo counts as JavaScript does.
    let text: String = text
        .chars()
        .take_while(|c| {
            let fits = c.len_utf16() <= room;
            room = room.saturating_sub(c.len_utf16());
            fits
        })
        .collect();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned() {
        let long = "x".repeat(200);
        for (text, expected) in [
            (" Mo\u{202e}\n  s\u{7} Mac ", Some("Mo s Mac")),
            ("\u{200f} \t", None),
            (&*long, Some(&long[..128])),
        ] {
            assert_eq!(clean(Some(text), 128).as_deref(), expected);
        }
        assert_eq!(clean(Some("ab😀"), 3).as_deref(), Some("ab"));
    }

    #[test]
    fn a_browser_that_says_nothing_is_known_by_its_header() {
        const MAC: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36";
        let device = |kind, more: &str| {
            let mut visit = Visit::of_owner();
            (visit.kind, visit.user_agent) = (kind, Some(format!("{MAC} {more}")));
            let device = Device::of(&visit);
            (device.name, device.app, device.platform)
        };
        let some = |text: &str| Some(text.to_owned());
        for (kind, more, expected) in [
            (
                Kind::Browser,
                "Chrome/1 Safari/1",
                (some("Chrome on macOS"), some("web"), None),
            ),
            (
                Kind::Browser,
                "Chrome/1 Safari/1 Edg/1",
                (some("Edge on macOS"), some("web"), None),
            ),
            (
                Kind::Mobile,
                "Electron/1",
                (None, some("desktop"), some("macos")),
            ),
            (Kind::Mobile, "Safari/1", (None, None, None)),
            (Kind::Cli, "", (None, some("cli"), None)),
        ] {
            assert_eq!(device(kind, more), expected, "{more}");
        }
    }

    #[test]
    fn the_reader_comes_first_and_programs_only_if_asked_for() {
        let (first, reader) = (Session::of("a"), Session::of("b"));
        let all = [&*first, &*reader];
        let shown = clients(all, &reader.id, false);
        let keys: Vec<_> = shown.iter().flat_map(|one| &one.device_key).collect();
        assert_eq!(keys, ["client:owner:b", "client:owner:a"]);
    }
}
