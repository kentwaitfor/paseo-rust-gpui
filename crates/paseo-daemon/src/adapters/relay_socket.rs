//! Opens WebSockets to a relay, through the proxy that the environment names if there is one.

use std::io::{Error, ErrorKind};
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpStream, lookup_host};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use url::Url;

use super::https::Https;

/// How long the relay may take for the first answer.
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(10);
/// A name can stand for several addresses, and the first ones may lead nowhere. Slow networks need
/// more than a moment for each.
const ADDRESS_LIMIT: Duration = Duration::from_secs(5);
/// More than this is no answer of a proxy.
const LONGEST_ANSWER: usize = 16 * 1024;

pub trait Transport: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Transport for T {}

pub type RelaySocket = WebSocketStream<Box<dyn Transport>>;

/// `largest` is the largest message that may come in, in bytes. The address has the daemon's id in
/// it, so no error may name it.
pub async fn dial(address: &Url, largest: usize) -> anyhow::Result<RelaySocket> {
    let opened = timeout(HANDSHAKE_LIMIT, open(address, largest)).await;
    opened.context("the relay did not answer in time")?
}

async fn open(address: &Url, largest: usize) -> anyhow::Result<RelaySocket> {
    let is_secure = address.scheme() == "wss";
    let host = address.host_str().context("the relay has no host")?;
    let port = address.port_or_known_default().unwrap_or(443);
    let proxy = Proxy::of(address, |name| std::env::var(name).ok());
    let mut stream: Box<dyn Transport> = match proxy {
        Some(proxy) => proxy.reach(host, port).await.context("proxy")?,
        None => Box::new(reach(host, port).await?),
    };
    if is_secure {
        let https = Https::usual()?;
        stream = Box::new(https.secure(bare(host), stream).await?);
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(largest))
        .max_frame_size(Some(largest));
    let opened =
        tokio_tungstenite::client_async_with_config(address.as_str(), stream, Some(config));
    let (socket, _) = opened.await?;
    Ok(socket)
}

/// Without the brackets around an IPv6 address.
fn bare(host: &str) -> &str {
    host.trim_start_matches('[').trim_end_matches(']')
}

async fn reach(host: &str, port: u16) -> std::io::Result<TcpStream> {
    let mut last = Error::new(ErrorKind::NotFound, "the name has no address");
    let addresses: Vec<_> = lookup_host((bare(host), port)).await?.collect();
    for (index, address) in addresses.iter().enumerate() {
        let connected = TcpStream::connect(address);
        // The last one has all the time that is left.
        let connected = match index + 1 == addresses.len() {
            true => connected.await,
            false => timeout(ADDRESS_LIMIT, connected)
                .await
                .unwrap_or_else(|_| Err(ErrorKind::TimedOut.into())),
        };
        match connected {
            Ok(stream) => {
                stream.set_nodelay(true)?;
                return Ok(stream);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Passes connections on. It sees where they go, but nothing of what is in them.
struct Proxy(Url);

impl Proxy {
    /// `None` if the address is to be reached directly.
    fn of(address: &Url, variable: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let either = |small: &str| variable(small).or_else(|| variable(&small.to_uppercase()));
        if is_near(address, &either("no_proxy").unwrap_or_default()) {
            return None;
        }
        let read = |name: &str| variable(name).as_deref().and_then(Self::read);
        let plain = || read("http_proxy").or_else(|| read("HTTP_PROXY"));
        if address.scheme() == "wss" {
            let secure = read("https_proxy").or_else(|| read("HTTPS_PROXY"));
            return secure.or_else(plain);
        }
        plain()
    }

    fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let url = match text.contains("://") {
            true => Url::parse(text),
            false => Url::parse(&format!("http://{text}")),
        };
        let url = url
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https"));
        if url.is_none() && !text.is_empty() {
            tracing::warn!("a proxy in the environment has no useful address and is not used");
        }
        url.map(Self)
    }

    async fn reach(&self, host: &str, port: u16) -> anyhow::Result<Box<dyn Transport>> {
        let Self(url) = self;
        let own = url.host_str().context("it has no host")?;
        let own_port = url.port_or_known_default().unwrap_or(80);
        let mut stream: Box<dyn Transport> = Box::new(reach(own, own_port).await?);
        if url.scheme() == "https" {
            stream = Box::new(Https::usual()?.secure(bare(own), stream).await?);
        }
        let to = format!("{host}:{port}");
        let mut request = format!("CONNECT {to} HTTP/1.1\r\nHost: {to}\r\n");
        if let Some(secret) = self.secret() {
            request += &format!("Proxy-Authorization: Basic {secret}\r\n");
        }
        request += "Proxy-Connection: close\r\n\r\n";
        stream.write_all(request.as_bytes()).await?;
        stream.flush().await?;
        // What comes after the empty line belongs to the relay already.
        let mut answer = vec![];
        while !answer.ends_with(b"\r\n\r\n") {
            ensure!(answer.len() < LONGEST_ANSWER, "its answer is too long");
            answer.push(stream.read_u8().await?);
        }
        let answer = String::from_utf8_lossy(&answer);
        match answer.split_whitespace().nth(1) {
            Some("200") => Ok(stream),
            Some(status) => bail!("it answered with status {status}"),
            None => bail!("it gave no answer"),
        }
    }

    /// The name and password in the proxy's address.
    fn secret(&self) -> Option<String> {
        let Self(url) = self;
        let password = url.password().unwrap_or_default();
        if url.username().is_empty() && password.is_empty() {
            return None;
        }
        let mut secret = decoded(url.username());
        secret.push(b':');
        secret.extend(decoded(password));
        Some(BASE64_STANDARD.encode(secret))
    }
}

fn decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(byte) = bytes.get(at) {
        let digits = bytes.get(at + 1..at + 3).filter(|_| *byte == b'%');
        let digits = digits.and_then(|digits| std::str::from_utf8(digits).ok());
        match digits.and_then(|digits| u8::from_str_radix(digits, 16).ok()) {
            Some(meant) => {
                decoded.push(meant);
                at += 3;
            }
            None => {
                decoded.push(*byte);
                at += 1;
            }
        }
    }
    decoded
}

/// Whether the list of exceptions names the address. This computer is always one.
fn is_near(address: &Url, exceptions: &str) -> bool {
    let host = address.host_str().unwrap_or_default().to_lowercase();
    let port = address.port_or_known_default();
    let exceptions = exceptions.to_lowercase();
    let named = exceptions.split([',', ' ', '\t', '\n']);
    let mut named = named.chain(["localhost", "127.0.0.1", "[::1]"]);
    named.any(|name| {
        let (name, wanted) = match name.rsplit_once(':') {
            Some((start, end)) if !start.is_empty() && !end.is_empty() => {
                match end.parse::<u16>() {
                    Ok(wanted) => (start, Some(wanted)),
                    Err(_) => (name, None),
                }
            }
            _ => (name, None),
        };
        if name == "*" {
            return true;
        }
        if wanted.is_some() && wanted != port {
            return false;
        }
        let name = name.strip_prefix('*').unwrap_or(name);
        let name = name.strip_prefix('.').unwrap_or(name);
        let inside = |host: &str| {
            host.strip_suffix(name)
                .is_some_and(|rest| rest.ends_with('.'))
        };
        !name.is_empty() && (host == name || inside(&host))
    })
}

#[cfg(test)]
mod tests {
    use futures_util::{SinkExt, StreamExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::Message;

    use super::*;

    fn proxy(address: &str, set: &[(&str, &str)]) -> Option<String> {
        let found = Proxy::of(&address.parse().unwrap(), |name| {
            let found = set.iter().find(|(known, _)| *known == name)?;
            Some(found.1.into())
        });
        found.map(|Proxy(url)| url.into())
    }

    /// The cases are those of Paseo's own rules.
    #[test]
    fn a_proxy_from_the_environment_counts_unless_an_exception_names_the_relay() {
        let relay = "wss://relay.example:443/ws";
        let both = [("https_proxy", "p:1"), ("HTTP_PROXY", "http://q:2")];
        assert_eq!(proxy(relay, &both).as_deref(), Some("http://p:1/"));
        assert_eq!(
            proxy("ws://relay.example:80/ws", &both).as_deref(),
            Some("http://q:2/")
        );
        assert_eq!(proxy(relay, &both[1..]).as_deref(), Some("http://q:2/"));
        assert_eq!(proxy(relay, &[("HTTPS_PROXY", "socks5://p:1")]), None);
        assert_eq!(proxy("ws://127.0.0.1:9/ws", &both), None);
        assert_eq!(proxy("ws://[::1]:9/ws", &both), None);
        let without = |exceptions| proxy(relay, &[both[0], ("NO_PROXY", exceptions)]).is_none();
        for near in [
            "*",
            "example",
            ".example",
            "*.example",
            "a, relay.example:443",
        ] {
            assert!(without(near), "{near}");
        }
        for other in ["", "ample", "relay.example:80", "other.example"] {
            assert!(!without(other), "{other}");
        }
    }

    #[tokio::test]
    async fn a_connection_can_go_through_a_proxy_with_a_password() {
        let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let between = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let place = between.local_addr().unwrap();
        let to = relay.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = relay.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            socket.send(Message::text("hello")).await.unwrap();
        });
        let asked = tokio::spawn(async move {
            let (mut client, _) = between.accept().await.unwrap();
            let mut asked = vec![];
            while !asked.ends_with(b"\r\n\r\n") {
                asked.push(client.read_u8().await.unwrap());
            }
            let mut relay = TcpStream::connect(to).await.unwrap();
            client.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
            tokio::spawn(async move {
                let _ = tokio::io::copy_bidirectional(&mut client, &mut relay).await;
            });
            String::from_utf8(asked).unwrap()
        });
        let proxy = Proxy(format!("http://us%3Aer:p%40ss@{place}").parse().unwrap());
        let stream = proxy.reach("relay.example", 443).await.unwrap();
        let opened = tokio_tungstenite::client_async("ws://relay.example/ws", stream).await;
        let (mut socket, _) = opened.unwrap();
        assert_eq!(
            socket.next().await.unwrap().unwrap(),
            Message::text("hello")
        );
        let secret = BASE64_STANDARD.encode("us:er:p@ss");
        assert_eq!(
            asked.await.unwrap(),
            format!(
                "CONNECT relay.example:443 HTTP/1.1\r\nHost: relay.example:443\r\n\
                 Proxy-Authorization: Basic {secret}\r\nProxy-Connection: close\r\n\r\n"
            )
        );
    }

    #[tokio::test]
    async fn an_error_does_not_name_the_address() {
        let address = "ws://127.0.0.1:1/ws?serverId=srv_secret".parse().unwrap();
        let error = dial(&address, 1024).await.err().unwrap();
        assert!(!format!("{error:#}").contains("srv_secret"));
    }
}
