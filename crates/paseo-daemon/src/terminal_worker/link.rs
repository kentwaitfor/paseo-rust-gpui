//! How a daemon gets through to a worker.

use std::io;
use std::path::Path;
use std::time::Duration;

use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::timeout;

use super::frames;
use super::messages::{Asked, Hello, Number, Request, Said, VERSION, Welcome};
use super::record::Record;

/// How long a worker may take to answer a first message.
pub const PATIENCE: Duration = Duration::from_secs(5);
const PATIENCE_OF_PROBE: Duration = Duration::from_secs(1);

/// The worker has let this daemon in.
pub struct Link {
    pub from: BufReader<OwnedReadHalf>,
    pub to: OwnedWriteHalf,
}

impl Link {
    pub async fn open(record: &Record, limit: Duration) -> io::Result<Self> {
        timeout(limit, Self::knock(record)).await?
    }

    async fn knock(record: &Record) -> io::Result<Self> {
        let (from, to) = UnixStream::connect(&record.socket_path).await?.into_split();
        let mut link = Self {
            from: BufReader::new(from),
            to,
        };
        let hello = Hello {
            secret: record.secret.clone(),
            protocol_version: VERSION,
        };
        link.to.write_all(&frames::frame(&hello)?).await?;
        let welcome: Option<Welcome> = frames::read(&mut link.from).await?;
        match welcome {
            Some(welcome) if welcome.pid == record.pid => Ok(link),
            Some(_) => Err(io::Error::other("another terminal worker answered")),
            None => Err(io::Error::other("the terminal worker let nobody in")),
        }
    }
}

/// Asks a worker to end with all its terminals. Returns when it says so, or when it is gone.
pub async fn shut_down(record: &Record, limit: Duration) -> io::Result<()> {
    timeout(limit, async {
        let mut link = Link::open(record, limit.min(Duration::from_secs(2))).await?;
        let number = Number(0);
        let asked = Asked {
            number,
            request: Request::Shutdown,
        };
        link.to.write_all(&frames::frame(&asked)?).await?;
        while let Some(said) = frames::read::<Said>(&mut link.from).await? {
            if matches!(said, Said::Reply(of, _) if of == number) {
                break;
            }
        }
        Ok(())
    })
    .await?
}

/// Whether anybody listens on the socket of a worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probed {
    Accepting,
    Refused,
    /// The system gave no clear answer.
    Unknown,
}

/// The worker lets go of a connection without a first message, so the daemon that it works for
/// notices nothing.
pub async fn probe(socket: &Path) -> Probed {
    match timeout(PATIENCE_OF_PROBE, UnixStream::connect(socket)).await {
        Ok(Ok(_)) => Probed::Accepting,
        Ok(Err(error)) => match error.kind() {
            io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound => Probed::Refused,
            _ => Probed::Unknown,
        },
        Err(_) => Probed::Unknown,
    }
}
