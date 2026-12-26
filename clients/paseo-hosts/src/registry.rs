//! The daemons that the app knows, as Paseo's app keeps them.
//!
//! Only connections to an address, a local socket or a relay, and those through SSH, can be read so
//! far. Whatever else is there, such as a connection of another kind, is written back as it was.

use std::fmt;

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::javascript::trim;
use crate::{
    About, Appearance, DaemonKey, Endpoint, Look, Offer, Password, Question, RelayRoute, Relayed,
    RemoteSsh,
};

/// Where Paseo keeps the list.
pub const REGISTRY: &str = "@paseo:daemon-registry";
/// Where a text goes that is no list, before a new one takes its place.
pub const UNREADABLE_REGISTRY: &str = "@paseo:daemon-registry:unreadable";

/// What a daemon calls itself. It stays the same at each of its addresses.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ServerId(String);

impl ServerId {
    pub fn new(text: &str) -> Option<Self> {
        let text = trim(text);
        (!text.is_empty()).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An address where a daemon listens itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Direct {
    pub endpoint: Endpoint,
    pub use_tls: bool,
}

impl Direct {
    fn id(&self) -> String {
        format!("direct:{}", self.endpoint)
    }

    fn to_value(&self) -> Value {
        json!({
            "id": self.id(),
            "type": "directTcp",
            "endpoint": self.endpoint.to_string(),
            "useTls": self.use_tls,
        })
    }
}

/// A Unix socket of a daemon on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketPath(String);

impl SocketPath {
    pub fn new(text: &str) -> Option<Self> {
        let text = trim(text);
        (!text.is_empty()).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One way to reach a daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connection {
    Tcp(Direct),
    /// Only its owner can use it, and the network has no part in it.
    Socket(SocketPath),
    Relay(Relayed),
    /// SSH leads to the machine, and the daemon listens only there.
    Ssh(RemoteSsh),
}

impl From<RemoteSsh> for Connection {
    fn from(way: RemoteSsh) -> Self {
        Self::Ssh(way)
    }
}

impl From<Relayed> for Connection {
    fn from(relayed: Relayed) -> Self {
        Self::Relay(relayed)
    }
}

impl From<Direct> for Connection {
    fn from(direct: Direct) -> Self {
        Self::Tcp(direct)
    }
}

impl Connection {
    /// Reads where a daemon says that it listens: a path, or an address of this network.
    pub fn from_listen(listen: &str) -> Option<Self> {
        let listen = trim(listen);
        if let Some(path) = listen.strip_prefix("unix://") {
            return SocketPath::new(path).map(Self::Socket);
        }
        if listen.starts_with('/') {
            return SocketPath::new(listen).map(Self::Socket);
        }
        let endpoint = Endpoint::read(listen)?.with_loopback_named();
        let use_tls = false;
        Some(Self::Tcp(Direct { endpoint, use_tls }))
    }

    /// The daemon at the other end runs on this machine.
    pub fn is_socket(&self) -> bool {
        matches!(self, Self::Socket(_))
    }

    /// Whether both lead to the same place in the same way.
    /// Without what was only learned about it, so that ways can be compared.
    pub(crate) fn way(&self) -> Self {
        match self {
            Self::Relay(relayed) => Self::Relay(Relayed {
                is_protected: false,
                ..relayed.clone()
            }),
            Self::Tcp(_) | Self::Socket(_) | Self::Ssh(_) => self.clone(),
        }
    }

    pub fn is_same_way(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Relay(one), Self::Relay(other)) => one.is_same_way(other),
            _ => self == other,
        }
    }

    fn relay_key(&self) -> Option<&DaemonKey> {
        match self {
            Self::Relay(relayed) => Some(&relayed.key),
            Self::Tcp(_) | Self::Socket(_) | Self::Ssh(_) => None,
        }
    }

    fn id(&self) -> String {
        match self {
            Self::Tcp(direct) => direct.id(),
            Self::Relay(relayed) => relayed.id(),
            Self::Ssh(way) => way.id(),
            Self::Socket(path) => format!("socket:{}", path.0),
        }
    }

    fn to_value(&self) -> Value {
        match self {
            Self::Tcp(direct) => direct.to_value(),
            Self::Relay(relayed) => relayed.to_value(),
            Self::Ssh(way) => way.to_value(),
            Self::Socket(path) => {
                json!({ "id": self.id(), "type": "directSocket", "path": path.0 })
            }
        }
    }

    /// What the report about the app hides beside the id. As in Paseo, that isn't the name of a
    /// machine that SSH leads to.
    fn hidden_place(&self) -> Option<String> {
        match self {
            Self::Tcp(direct) => Some(direct.endpoint.to_string()),
            Self::Relay(relayed) => Some(relayed.endpoint.to_string()),
            Self::Socket(path) => Some(path.0.clone()),
            Self::Ssh(_) => None,
        }
    }
}

/// A daemon that the app knows, with every way to reach it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    server_id: ServerId,
    password: Option<Password>,
    label: String,
    appearance: Appearance,
    connections: Vec<Connection>,
    preferred: String,
    created_at: String,
    updated_at: String,
}

impl Host {
    pub fn server_id(&self) -> &ServerId {
        &self.server_id
    }

    pub fn password(&self) -> Option<&Password> {
        self.password.as_ref()
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn appearance(&self) -> &Appearance {
        &self.appearance
    }

    /// Every way to reach it. There is always one.
    pub fn connections(&self) -> &[Connection] {
        &self.connections
    }

    /// The one that is marked as preferred, whatever kind it is.
    pub(crate) fn chosen(&self) -> Option<&Connection> {
        let mut ways = self.connections.iter();
        ways.find(|it| it.id() == self.preferred)
    }

    /// The one to try first. As in Paseo, a socket comes before every network.
    pub fn preferred(&self) -> &Connection {
        let rank = |it: &&Connection| (!it.is_socket(), it.id() != self.preferred);
        let first = self.connections.iter().min_by_key(rank);
        first.expect("a host has a connection")
    }

    fn to_value(&self, unread: &[Unread]) -> Value {
        let known = self.connections.iter().map(Connection::to_value);
        let unread = unread.iter().map(|unread| unread.0.clone());
        let mut value = json!({
            "serverId": self.server_id.0,
            "label": self.label,
            "appearance": self.appearance,
            "lifecycle": {},
            "connections": known.chain(unread).collect::<Vec<_>>(),
            "preferredConnectionId": self.preferred,
            "createdAt": self.created_at,
            "updatedAt": self.updated_at,
        });
        if let Some(password) = &self.password {
            value["password"] = password.reveal().into();
        }
        value
    }
}

/// Something that another version wrote. It can hold a password, so it never shows.
#[derive(Clone, PartialEq, Eq)]
struct Unread(Value);

impl fmt::Debug for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Unread(hidden)")
    }
}

/// The text is no list of hosts. It says no more, because the text can hold passwords.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("The kept hosts can't be read")]
pub struct NotARegistry;

/// Every daemon that the app knows, in the order in which they were added.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registry {
    hosts: Vec<Host>,
    unread: Vec<Unread>,
    /// Connections that were with a host. They wait for that host if it goes.
    unread_connections: Vec<(ServerId, Vec<Unread>)>,
}

impl Registry {
    /// A host without a time gets `now`, in the form of [`Host`]'s other times.
    pub fn read(text: &str, now: &str) -> Result<Self, NotARegistry> {
        let entries: Vec<Value> = serde_json::from_str(text).map_err(|_| NotARegistry)?;
        let mut registry = Self::default();
        for entry in entries {
            match read_host(&entry, now) {
                Some((host, unread)) => {
                    let id = host.server_id.clone();
                    registry.unread_connections.push((id, unread));
                    registry.hosts.push(host);
                }
                None => registry.unread.push(Unread(entry)),
            }
        }
        Ok(registry)
    }

    /// With the passwords, as Paseo keeps them. This text is only for the app's own storage.
    pub fn to_text(&self) -> String {
        let is_replaced = |unread: &&Unread| {
            let id = unread.0["serverId"].as_str().map(trim);
            id.is_some_and(|id| self.hosts.iter().any(|host| host.server_id.0 == id))
        };
        let hosts = self.hosts.iter().map(|host| {
            let mut unread = self.unread_connections.iter();
            let unread = unread.find(|(id, _)| *id == host.server_id);
            host.to_value(unread.map_or(&[], |(_, unread)| unread))
        });
        let unread = self.unread.iter().filter(|unread| !is_replaced(unread));
        let unread = unread.map(|unread| unread.0.clone());
        Value::Array(hosts.chain(unread).collect()).to_string()
    }

    pub fn hosts(&self) -> &[Host] {
        &self.hosts
    }

    /// The kinds of the ways to a host that could not be read, in Paseo's words.
    pub fn unread_ways(&self, id: &ServerId) -> impl Iterator<Item = &str> {
        let of_host = self
            .unread_connections
            .iter()
            .filter(move |(it, _)| it == id);
        of_host.flat_map(|(_, unread)| {
            unread
                .iter()
                .map(|way| way.0["type"].as_str().unwrap_or(""))
        })
    }

    /// The passwords and addresses of all hosts, also those that could not be read. A report about the
    /// app may have none of them.
    pub fn secrets(&self) -> Vec<String> {
        const OF_HOST: [&str; 1] = ["password"];
        const OF_WAY: [&str; 7] = [
            "id",
            "endpoint",
            "relayEndpoint",
            "daemonPublicKeyB64",
            "routeId",
            "path",
            "password",
        ];
        fn texts(of: &Value, names: &'static [&'static str]) -> impl Iterator<Item = String> {
            let texts = names.iter().filter_map(|name| of[*name].as_str());
            texts.map(str::to_owned)
        }
        let known = self.hosts.iter().flat_map(|host| {
            let password = host.password.iter().map(|it| it.reveal().to_owned());
            let ways = host.connections.iter();
            let own = |way: &Connection| {
                let key = way.relay_key().map(|key| key.as_str().to_owned());
                let route = match way {
                    Connection::Relay(relayed) => relayed.route.as_ref(),
                    Connection::Tcp(_) | Connection::Socket(_) | Connection::Ssh(_) => None,
                };
                let route = route.map(|route| route.as_str().to_owned());
                [Some(way.id()), way.hidden_place(), key, route]
            };
            password.chain(ways.flat_map(own).flatten())
        });
        let unread_ways = self
            .unread_connections
            .iter()
            .flat_map(|(_, unread)| unread);
        let unread_ways = unread_ways.flat_map(|way| texts(&way.0, &OF_WAY));
        let unread = self.unread.iter().flat_map(|host| {
            let ways = host.0["connections"].as_array().into_iter().flatten();
            texts(&host.0, &OF_HOST).chain(ways.flat_map(|way| texts(way, &OF_WAY)))
        });
        known.chain(unread_ways).chain(unread).collect()
    }

    /// The daemon that was reached at this address before.
    pub fn host_at(&self, connection: &Connection) -> Option<&Host> {
        let named = |it: &Connection| match it {
            Connection::Tcp(it) => Connection::Tcp(Direct {
                endpoint: it.endpoint.clone().with_loopback_named(),
                use_tls: it.use_tls,
            }),
            Connection::Socket(_) | Connection::Relay(_) | Connection::Ssh(_) => it.clone(),
        };
        let is_it = |known: &Connection| named(known).is_same_way(&named(connection));
        let mut hosts = self.hosts.iter();
        hosts.find(|host| host.connections.iter().any(is_it))
    }

    pub fn rename(&mut self, id: &ServerId, label: &str, now: &str) {
        self.change(id, now, |host| trim(label).clone_into(&mut host.label));
    }

    pub fn change_look(&mut self, id: &ServerId, look: Look, now: &str) {
        self.change(id, now, |host| host.appearance.change(look));
    }

    /// Also if the daemon did not take it yet, as in Paseo.
    pub fn set_password(&mut self, id: &ServerId, password: Password, now: &str) {
        self.change(id, now, |host| host.password = Some(password));
    }

    fn change(&mut self, id: &ServerId, now: &str, apply: impl FnOnce(&mut Host)) {
        if let Some(host) = self.hosts.iter_mut().find(|host| host.server_id == *id) {
            apply(host);
            host.updated_at = now.into();
        }
    }

    /// Forgets a host with all ways to reach it, also those that could not be read.
    pub fn remove(&mut self, id: &ServerId) {
        self.hosts.retain(|host| host.server_id != *id);
        self.unread_connections.retain(|(host, _)| host != id);
        self.unread
            .retain(|unread| unread.0["serverId"].as_str().map(trim) != Some(id.as_str()));
    }

    /// Forgets one way to reach a host. Without any, the host goes too.
    pub fn remove_connection(&mut self, id: &ServerId, connection: &Connection, now: &str) {
        let Some(host) = self.hosts.iter().find(|host| host.server_id == *id) else {
            return;
        };
        if host.connections.iter().all(|it| it.is_same_way(connection)) {
            self.remove(id);
            return;
        }
        self.change(id, now, |host| {
            host.connections.retain(|it| !it.is_same_way(connection));
            if host.preferred == connection.id() {
                host.preferred = host.connections[0].id();
            }
        });
    }

    /// What to ask before a pairing link is followed. Nothing if exactly this way is known.
    pub fn question(&self, offer: &Offer) -> Option<Question> {
        let way = Connection::Relay(offer.into());
        let host = self.hosts.iter().find(|it| it.server_id == offer.server_id);
        let about = match host {
            None => About::NewHost,
            Some(host) => {
                let label = host.label.clone();
                if let Some(key) = replaced_key(&host.connections, &way) {
                    let fingerprint = key.fingerprint();
                    About::KeyChanged { label, fingerprint }
                } else if host.connections.iter().any(|it| it.is_same_way(&way)) {
                    return None;
                } else {
                    About::ChangedConnection { label }
                }
            }
        };
        Some(Question {
            server_id: offer.server_id.clone(),
            fingerprint: offer.key.fingerprint(),
            relay: offer.endpoint.clone(),
            about,
        })
    }

    /// The kept password for the daemon of a pairing link. Only the daemon that it was typed for gets
    /// it, which its key proves.
    pub fn password_for(&self, offer: &Offer) -> Option<&Password> {
        let mut hosts = self.hosts.iter();
        let host = hosts.find(|host| host.server_id == offer.server_id)?;
        let mut keys = host.connections.iter().filter_map(Connection::relay_key);
        let is_it = keys.next()? == &offer.key && keys.all(|key| *key == offer.key);
        host.password.as_ref().filter(|_| is_it)
    }

    /// Keeps a daemon that was reached. If the app knows it already, or knows another one at that
    /// very address, the new connection joins what is known.
    pub fn keep(&mut self, reached: Reached, now: &str) {
        self.join(reached, false, now);
    }

    /// Like [`Self::keep`], and this connection is the preferred one from now on.
    pub fn keep_preferred(&mut self, reached: Reached, now: &str) {
        self.join(reached, true, now);
    }

    fn join(&mut self, reached: Reached, is_preferred: bool, now: &str) {
        let Reached {
            server_id,
            label,
            connection,
            password,
        } = reached;
        let label = label
            .map(|label| trim(&label).to_owned())
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| server_id.0.clone());
        let is_same = |host: &Host| {
            let mut ways = host.connections.iter();
            host.server_id == server_id || ways.any(|way| way.is_same_way(&connection))
        };
        let Some(place) = self.hosts.iter().position(is_same) else {
            self.hosts.push(Host {
                password,
                label,
                appearance: Appearance::default(),
                preferred: connection.id(),
                connections: vec![connection],
                created_at: now.into(),
                updated_at: now.into(),
                server_id,
            });
            return;
        };
        let known: Vec<Host> = self.hosts.extract_if(.., |host| is_same(host)).collect();
        let named = known.iter().find(|host| host.server_id == server_id);
        let before = named.unwrap_or(&known[0]).clone();

        // A host has one daemon. With another key it is another daemon, which must not get the
        // password of the one before.
        let ways = known.iter().flat_map(|host| &host.connections);
        let is_other = replaced_key(ways, &connection).is_some();
        let before_password = before.password.clone().filter(|_| !is_other);
        let mut connections: Vec<Connection> = vec![];
        let mut is_there = false;
        let is_kept = |old: &&Connection| !is_other || old.relay_key().is_none();
        let ways = known.iter().flat_map(|host| &host.connections);
        for old in ways.clone().filter(is_kept) {
            if old.id() != connection.id() {
                connections.push(old.clone());
            } else if !is_there {
                connections.push(connection.clone());
                is_there = true;
            }
        }
        let id = connection.id();
        let protected = protected_keys(ways.filter(is_kept).chain([&connection]));
        if !is_there {
            connections.push(connection);
        }
        protect(&mut connections, &protected);
        let is_kept = |it: &Connection| it.id() == before.preferred;
        let preferred = if !is_preferred && connections.iter().any(is_kept) {
            before.preferred.clone()
        } else {
            id
        };
        let is_named_by_id = before.label == before.server_id.0;
        let created_at = known.iter().map(|host| &host.created_at).min();
        let mut after = Host {
            password: password.or(before_password),
            label: if is_named_by_id {
                label
            } else {
                before.label.clone()
            },
            connections,
            preferred,
            created_at: created_at.unwrap_or(&before.created_at).clone(),
            server_id,
            ..before.clone()
        };
        if after != before || known.len() > 1 {
            after.updated_at = now.into();
        }
        self.hosts.insert(place, after);
    }
}

/// The key of another daemon, whose place this connection would take.
fn replaced_key<'a>(
    known: impl IntoIterator<Item = &'a Connection>,
    new: &Connection,
) -> Option<&'a DaemonKey> {
    let new = new.relay_key()?;
    let mut keys = known.into_iter().filter_map(Connection::relay_key);
    keys.find(|key| *key != new)
}

/// The daemons that are known to have the newer encryption.
fn protected_keys<'a>(ways: impl Iterator<Item = &'a Connection>) -> Vec<DaemonKey> {
    let keys = ways.filter_map(|way| match way {
        Connection::Relay(relayed) if relayed.is_protected => Some(relayed.key.clone()),
        _ => None,
    });
    keys.collect()
}

/// What is known of a daemon holds over every relay.
fn protect(ways: &mut [Connection], protected: &[DaemonKey]) {
    for way in ways {
        if let Connection::Relay(relayed) = way {
            relayed.is_protected |= protected.contains(&relayed.key);
        }
    }
}

/// A daemon that answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reached {
    pub server_id: ServerId,
    /// The name of its machine.
    pub label: Option<String>,
    pub connection: Connection,
    pub password: Option<Password>,
}

/// `null` is not the same as nothing here.
fn there<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KeptHost {
    server_id: String,
    #[serde(default, deserialize_with = "there")]
    password: Option<String>,
    #[serde(default, deserialize_with = "there")]
    label: Option<String>,
    #[serde(default, deserialize_with = "there")]
    appearance: Option<Appearance>,
    #[serde(default, rename = "lifecycle", deserialize_with = "there")]
    _lifecycle: Option<Nothing>,
    connections: Vec<Value>,
    #[serde(default)]
    preferred_connection_id: Option<String>,
    #[serde(default, deserialize_with = "there")]
    created_at: Option<String>,
    #[serde(default, deserialize_with = "there")]
    updated_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KeptDirect {
    #[serde(default, rename = "id", deserialize_with = "there")]
    _id: Option<String>,
    #[serde(rename = "type")]
    _kind: DirectTcp,
    endpoint: String,
    #[serde(default, deserialize_with = "there")]
    use_tls: Option<bool>,
    #[serde(default, deserialize_with = "there")]
    password: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptSocket {
    #[serde(default, rename = "id", deserialize_with = "there")]
    _id: Option<String>,
    #[serde(rename = "type")]
    _kind: DirectSocket,
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KeptRelay {
    #[serde(default, rename = "id", deserialize_with = "there")]
    _id: Option<String>,
    #[serde(rename = "type")]
    _kind: RelayKind,
    relay_endpoint: String,
    #[serde(default, deserialize_with = "there")]
    use_tls: Option<bool>,
    daemon_public_key_b64: String,
    #[serde(default, deserialize_with = "there")]
    route_id: Option<String>,
    #[serde(default, deserialize_with = "there")]
    minimum_security_mode: Option<SecurityMode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum RelayKind {
    Relay,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum SecurityMode {
    Protected,
}

impl KeptRelay {
    /// `Err` if it is of a kind that isn't known, and `None` if it leads nowhere.
    fn read(value: &Value) -> Result<Option<Relayed>, serde_json::Error> {
        let kept = Self::deserialize(value)?;
        let route = kept.route_id.map(|route| {
            let route = RelayRoute::new(&route);
            route.ok_or_else(|| serde::de::Error::custom("not a route"))
        });
        let route = route.transpose()?;
        let endpoint = Endpoint::read(&kept.relay_endpoint);
        let key = DaemonKey::new(&kept.daemon_public_key_b64);
        Ok(endpoint.zip(key).map(|(endpoint, key)| Relayed {
            endpoint,
            use_tls: kept.use_tls,
            key,
            route,
            is_protected: kept.minimum_security_mode.is_some(),
        }))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KeptSsh {
    #[serde(default, rename = "id", deserialize_with = "there")]
    _id: Option<String>,
    #[serde(rename = "type")]
    _kind: SshKind,
    host: String,
    #[serde(default, deserialize_with = "there")]
    ssh_port: Option<f64>,
    #[serde(default, deserialize_with = "there")]
    daemon_port: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum SshKind {
    RemoteSsh,
}

#[derive(Deserialize)]
enum DirectSocket {
    #[serde(rename = "directSocket")]
    DirectSocket,
}

#[derive(Deserialize)]
enum DirectTcp {
    #[serde(rename = "directTcp")]
    DirectTcp,
}

fn read_host(entry: &Value, now: &str) -> Option<(Host, Vec<Unread>)> {
    // Serde also takes a list for a struct.
    entry.as_object()?;
    let kept = KeptHost::deserialize(entry).ok()?;
    let server_id = ServerId::new(&kept.server_id)?;
    let is_time = |time: &Option<String>| time.as_deref().is_none_or(is_time);
    if !is_time(&kept.created_at) || !is_time(&kept.updated_at) {
        return None;
    }
    let mut connections = vec![];
    let mut unread = vec![];
    let mut older_password = None;
    for connection in kept.connections {
        let socket = connection
            .is_object()
            .then(|| KeptSocket::deserialize(&connection));
        if let Some(Ok(socket)) = socket {
            connections.extend(SocketPath::new(&socket.path).map(Connection::Socket));
            continue;
        }
        let relayed = connection.is_object().then(|| KeptRelay::read(&connection));
        if let Some(Ok(relayed)) = relayed {
            connections.extend(relayed.map(Connection::Relay));
            continue;
        }
        let ssh = connection
            .is_object()
            .then(|| KeptSsh::deserialize(&connection));
        if let Some(Ok(kept)) = ssh {
            let way = RemoteSsh::kept(&kept.host, kept.ssh_port, kept.daemon_port);
            connections.extend(way.map(Connection::Ssh));
            continue;
        }
        let read = connection
            .is_object()
            .then(|| KeptDirect::deserialize(&connection).ok())
            .flatten();
        let Some(direct) = read else {
            unread.push(Unread(connection));
            continue;
        };
        // Older versions kept the password with the address.
        older_password = older_password.or(direct.password.and_then(Password::new));
        if let Some(endpoint) = Endpoint::read(&direct.endpoint) {
            connections.push(Connection::Tcp(Direct {
                endpoint: endpoint.with_loopback_named(),
                use_tls: direct.use_tls.unwrap_or(false),
            }));
        }
    }
    let preferred = kept
        .preferred_connection_id
        .filter(|id| connections.iter().any(|it: &Connection| it.id() == *id))
        .or_else(|| Some(connections.first()?.id()))?;
    let label = kept.label.as_deref().map(trim).filter(|it| !it.is_empty());
    let mut appearance = kept.appearance.unwrap_or_default();
    appearance.icon = appearance
        .icon
        .map(|icon| trim(&icon).to_owned())
        .filter(|icon| !icon.is_empty());
    let host = Host {
        password: match kept.password {
            Some(password) => Password::new(password),
            None => older_password,
        },
        label: label.unwrap_or(&server_id.0).to_owned(),
        appearance,
        connections,
        preferred,
        created_at: kept.created_at.unwrap_or_else(|| now.into()),
        updated_at: kept.updated_at.unwrap_or_else(|| now.into()),
        server_id,
    };
    Some((host, unread))
}

/// Whether it is a date with a time and an offset, as Paseo checks it: `2026-12-25T09:00:00.000Z`.
fn is_time(text: &str) -> bool {
    fn number(text: &str, digits: usize) -> Option<u32> {
        let is_plain = text.len() == digits && text.bytes().all(|byte| byte.is_ascii_digit());
        is_plain.then(|| text.parse().ok())?
    }
    fn clock(text: &str) -> Option<()> {
        let (hour, minute) = text.split_once(':')?;
        (number(hour, 2)? < 24 && number(minute, 2)? < 60).then_some(())
    }
    fn read(text: &str) -> Option<()> {
        let (date, time) = text.split_once('T')?;
        let mut parts = date.splitn(3, '-');
        let year = number(parts.next()?, 4)?;
        let month = number(parts.next()?, 2)?;
        let day = number(parts.next()?, 2)?;
        let is_leap =
            year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if is_leap => 29,
            2 => 28,
            _ => return None,
        };
        if !(1..=days).contains(&day) {
            return None;
        }
        let time = match time.strip_suffix('Z') {
            Some(time) => time,
            None => {
                let sign = time.rfind(['+', '-'])?;
                clock(&time[sign + 1..])?;
                &time[..sign]
            }
        };
        clock(time.get(..5)?)?;
        let seconds = time[5..].strip_prefix(':')?;
        let (seconds, part) = match seconds.split_once('.') {
            Some((seconds, part)) => (seconds, Some(part)),
            None => (seconds, None),
        };
        let part = part.is_none_or(|part| number(part, part.len().max(1)).is_some());
        (number(seconds, 2)? < 60 && part).then_some(())
    }
    read(text).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-25T09:00:00.000Z";

    #[test]
    fn a_host_goes_with_its_last_connection() {
        let text = r#"[{"serverId":"one","connections":[
            {"type":"directTcp","endpoint":"box:1"},{"type":"directTcp","endpoint":"box:2"}]}]"#;
        let mut registry = Registry::read(text, NOW).unwrap();
        let id = ServerId::new("one").unwrap();
        let first = registry.hosts()[0].connections()[0].clone();
        assert_eq!(*registry.hosts()[0].preferred(), first);
        registry.remove_connection(&id, &first, NOW);
        let left = registry.hosts()[0].preferred().clone();
        assert_eq!(left, Connection::from_listen("box:2").unwrap());
        registry.remove_connection(&id, &left, NOW);
        assert_eq!(registry, Registry::default());
    }

    #[test]
    fn a_socket_comes_first() {
        let text = r#"[{"serverId":"one","password":"p","connections":[
            {"type":"directTcp","endpoint":"box:1"}],"preferredConnectionId":"direct:box:1"}]"#;
        let mut registry = Registry::read(text, NOW).unwrap();
        let reached = |listen: &str| Reached {
            server_id: ServerId::new("one").unwrap(),
            label: None,
            connection: Connection::from_listen(listen).unwrap(),
            password: None,
        };
        registry.keep(reached(" unix:///a/x.sock "), NOW);
        registry.keep(reached("/a/x.sock"), NOW);
        let host = &registry.hosts()[0];
        assert_eq!(
            (host.connections().len(), host.preferred.as_str()),
            (2, "direct:box:1")
        );
        assert_eq!(*host.preferred(), reached("/a/x.sock").connection);

        registry.keep_preferred(reached("/a/y.sock"), NOW);
        let read = Registry::read(&registry.to_text(), NOW).unwrap();
        assert_eq!(read, registry);
        let host = &read.hosts()[0];
        assert_eq!(*host.preferred(), reached("/a/y.sock").connection);
        assert_eq!(host.password(), Password::new("p").as_ref());
        assert_eq!(
            registry.host_at(&reached("/a/x.sock").connection),
            Some(host)
        );
        for listen in ["", "unix://", "nowhere"] {
            assert_eq!(Connection::from_listen(listen), None, "{listen}");
        }
    }

    #[test]
    fn what_could_not_be_read_goes_with_its_host() {
        let text = r#"[
            {"serverId":"one","connections":[{"type":"directTcp","endpoint":"box:1"},{"type":"newer"}]},
            {"serverId":" one ","connections":[],"newer":true},
            {"serverId":"two","connections":[],"newer":true}]"#;
        let mut registry = Registry::read(text, NOW).unwrap();
        registry.remove(&ServerId::new("one").unwrap());
        assert_eq!(registry.to_text().matches("serverId").count(), 1);
    }

    #[test]
    fn no_debug_text_shows_a_password() {
        let text = r#"[
            {"serverId":"one","password":"my-secret","connections":[
                {"type":"directTcp","endpoint":"box:6767"},{"type":"newer","password":"my-secret"}]},
            {"serverId":"two","password":"my-secret","connections":[],"newer":true}]"#;
        let registry = Registry::read(text, NOW).unwrap();
        assert_eq!(registry.hosts().len(), 1);
        assert!(!format!("{registry:?}").contains("my-secret"));
        assert_eq!(registry.to_text().matches("my-secret").count(), 3);
        let error = Registry::read(r#""my-secret""#, NOW).unwrap_err();
        assert!(!format!("{error} {error:?}").contains("my-secret"));
    }

    #[test]
    fn a_time_has_a_date_and_an_offset() {
        for time in [NOW, "2024-02-29T23:59:59Z", "2026-01-01T00:00:00+09:00"] {
            assert!(is_time(time), "{time}");
        }
        for time in [
            "",
            "2026-12-25",
            "2026-12-25T09:00Z",
            "2025-02-29T00:00:00Z",
            "2026-12-25T09:00:00",
            "2026-12-25T24:00:00Z",
            "2026-12-25T09:00:00.Z",
            "2026-12-25T09:00é",
        ] {
            assert!(!is_time(time), "{time}");
        }
    }
}
