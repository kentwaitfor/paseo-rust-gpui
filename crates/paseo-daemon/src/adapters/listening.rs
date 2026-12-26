//! Where the daemon takes connections: at an address of the network, or at a file that is a socket.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::net::SocketAddr;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, bail};
use axum::serve::{ListenerExt, TapIo};
use indexmap::IndexSet;
use tokio::net::{TcpListener, TcpStream, UnixListener};

use super::owner_socket;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    /// The host is a name or an IP address. Port 0 leaves the choice to the system.
    Network {
        host: String,
        port: u16,
    },
    Socket(PathBuf),
}

/// Listens until it is dropped.
pub enum Listener {
    Network(TcpListener),
    Socket(SocketFile, UnixListener),
}

/// The file goes away when this is dropped.
pub struct SocketFile(PathBuf);

impl Drop for SocketFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Address {
    /// Whether nobody on another computer can connect.
    pub fn is_near(&self) -> bool {
        match self {
            Self::Network { host, .. } => {
                let host = host.trim().to_lowercase();
                ["localhost", "127.0.0.1", "::1"].contains(&&*host)
            }
            Self::Socket(_) => true,
        }
    }

    pub async fn open(&self) -> anyhow::Result<Listener> {
        let opened = match self {
            Self::Network { host, port } => TcpListener::bind((&**host, *port))
                .await
                .map(Listener::Network),
            Self::Socket(path) => socket(path),
        };
        opened.with_context(|| format!("cannot listen on {self}"))
    }

    /// With the port that the system chose.
    pub fn with_port(mut self, bound: SocketAddr) -> Self {
        if let Self::Network { port, .. } = &mut self {
            *port = bound.port();
        }
        self
    }
}

fn socket(path: &Path) -> std::io::Result<Listener> {
    tokio::task::block_in_place(|| owner_socket::remove_old(path))?;
    let listener = UnixListener::bind(path)?;
    Ok(Listener::Socket(SocketFile(path.to_owned()), listener))
}

/// A network address besides the main one.
#[derive(Debug, Clone)]
pub struct Extra {
    /// As the user wrote it. Another way to write it is another address.
    text: String,
    host: String,
    pub port: NonZeroU16,
}

impl PartialEq for Extra {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for Extra {}

impl Hash for Extra {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.text.hash(state);
    }
}

impl Extra {
    pub async fn open(&self) -> std::io::Result<TcpListener> {
        TcpListener::bind((&*self.host, self.port.get())).await
    }
}

impl FromStr for Extra {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> anyhow::Result<Self> {
        let wrong = || format!("Invalid extra TCP listen address: {text}");
        let (named, digits) = text.rsplit_once(':').with_context(wrong)?;
        let is_whole = !named.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
        match text.parse() {
            Ok(Address::Network { host, port }) if is_whole => Ok(Self {
                text: text.into(),
                host,
                port: NonZeroU16::new(port).with_context(wrong)?,
            }),
            _ => bail!(wrong()),
        }
    }
}

impl fmt::Display for Extra {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

pub fn is_socket(listen: &str) -> bool {
    listen.starts_with(['/', '~']) || listen.starts_with("unix://")
}

/// Splits a setting with commas into the main address and the others. The name of a socket can
/// have commas.
pub fn split(listen: &str) -> anyhow::Result<(&str, Vec<Extra>)> {
    if is_socket(listen) {
        return Ok((listen, Vec::new()));
    }
    let mut all = listen.split(',').map(str::trim);
    let main = all.next().unwrap_or_default();
    let more = all.map(str::parse).collect::<Result<IndexSet<_>, _>>()?;
    Ok((main, more.into_iter().collect()))
}

/// Small messages leave at once, as from Node's servers. Otherwise the system holds one back until
/// the client has confirmed the message before it.
pub fn without_delay(listener: TcpListener) -> TapIo<TcpListener, fn(&mut TcpStream)> {
    listener.tap_io(|connection| {
        if let Err(error) = connection.set_nodelay(true) {
            tracing::warn!(%error, "small messages to a client may be late");
        }
    })
}

impl FromStr for Address {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> anyhow::Result<Self> {
        if let Some(path) = text.strip_prefix("unix://") {
            return Ok(Self::Socket(path.into()));
        }
        // Paseo takes `~` for a folder with that name.
        if text.starts_with(['/', '~']) {
            return Ok(Self::Socket(text.into()));
        }
        let digits = text.trim();
        let (host, port) = match text.rsplit_once(':') {
            _ if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) => {
                ("", digits)
            }
            Some(parts) => parts,
            None => bail!("Invalid listen string: {text}"),
        };
        let port = port.trim().parse();
        let port = port.with_context(|| format!("Invalid port in listen string: {text}"))?;
        let bare = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'));
        let host = match bare.unwrap_or(host) {
            "" => "127.0.0.1",
            host => host,
        };
        Ok(Self::Network {
            host: host.into(),
            port,
        })
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network { host, port } if host.contains(':') => write!(f, "[{host}]:{port}"),
            Self::Network { host, port } => write!(f, "{host}:{port}"),
            Self::Socket(path) => path.display().fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn an_address_can_be_a_port_a_host_with_a_port_or_a_file() {
        let shown = |text: &str| text.parse::<Address>().map(|address| address.to_string());
        for (text, expected) in [
            ("7000", "127.0.0.1:7000"),
            (":7000", "127.0.0.1:7000"),
            ("localhost:0", "localhost:0"),
            ("0.0.0.0:7000", "0.0.0.0:7000"),
            ("[::1]:7000", "[::1]:7000"),
            ("::1:7000", "[::1]:7000"),
            ("/tmp/a.sock", "/tmp/a.sock"),
            ("unix:///tmp/a.sock", "/tmp/a.sock"),
        ] {
            assert_eq!(shown(text).unwrap(), expected, "{text}");
        }
        for text in ["", "localhost", "localhost:", "localhost:x", "a:70000"] {
            let error = shown(text).unwrap_err().to_string();
            assert!(error.starts_with("Invalid "), "{error}");
        }
    }

    #[test]
    fn a_setting_can_have_several_addresses() {
        let of = |text: &str| {
            let (main, more) = split(text).unwrap();
            let more: Vec<_> = more.iter().map(ToString::to_string).collect();
            (main.to_owned(), more.join(" "))
        };
        let all = |main: &str, more: &str| (main.to_owned(), more.to_owned());
        assert_eq!(of("7000"), all("7000", ""));
        let several = " 7000 , a:1,[::1]:2,a:1, a:01";
        assert_eq!(of(several), all("7000", "a:1 [::1]:2 a:01"));
        for socket in ["/tmp/a,b.sock", "unix:///tmp/a,127.0.0.1:1", "~/a,b"] {
            assert_eq!(of(socket), all(socket, ""));
        }
        for wrong in [
            "", "7001", ":7001", "a:0", "a:x", "a:65536", "a:1 a", "/a:1",
        ] {
            let error = split(&format!("7000,{wrong}")).unwrap_err().to_string();
            assert!(
                error.starts_with("Invalid extra TCP listen address"),
                "{error}"
            );
        }
    }

    #[tokio::test]
    async fn sends_small_messages_to_clients_at_once() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut listener = without_delay(listener);
        let _client = TcpStream::connect(address).await.unwrap();
        let (connection, _) = axum::serve::Listener::accept(&mut listener).await;
        assert!(connection.nodelay().unwrap());
    }

    #[test]
    fn only_this_computer_reaches_its_own_addresses_and_files() {
        let is_near = |text: &str| text.parse::<Address>().unwrap().is_near();
        assert!(["localhost:1", "127.0.0.1:1", "[::1]:1", "/a"].map(is_near) == [true; 4]);
        assert!(["0.0.0.0:1", "[::]:1", "box:1"].map(is_near) == [false; 3]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_socket_goes_away_with_its_listener() {
        // The system's own temporary folder has too long a name for a socket on a Mac.
        let folder = TestFolder(PathBuf::from("/tmp").join(uuid::Uuid::new_v4().to_string()));
        std::fs::create_dir(&folder.0).unwrap();
        let path = folder.0.join("a.sock");
        let address: Address = path.to_str().unwrap().parse().unwrap();
        let first = address.open().await.unwrap();
        assert!(address.open().await.is_err());
        drop(first);
        assert!(!path.exists());
        std::fs::write(&path, "").unwrap();
        assert!(address.open().await.is_err());
        assert!(path.exists());
    }
}
