//! The daemon's lasting connection to a relay, over which it hears of clients.

use std::collections::HashMap;
use std::pin::{Pin, pin};
use std::time::Duration;

use futures_util::{Sink, SinkExt, Stream, StreamExt};
use paseo_relay::Close;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::{Error, Message};

/// How often the daemon looks whether the relay is still there.
const PING: Duration = Duration::from_secs(10);
/// A relay that is silent for longer is gone, even if the network has not noticed.
const SILENCE_LIMIT: Duration = Duration::from_secs(30);
/// How long the relay may take to say something after the connection is open.
const READY_LIMIT: Duration = Duration::from_secs(8);
/// The longest wait before the daemon tries again.
const LONGEST_PAUSE: u32 = 30;
const GOODBYE_LIMIT: Duration = Duration::from_secs(1);

const CLIENT_LEFT: Close = Close {
    code: 1001,
    reason: "Client disconnected",
};

/// With what a client's connection ends. If the sender is dropped, it ends without a reason.
pub type Farewell = Close;

/// Why the daemon leaves the relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// The user turned it off. Clients that came through it have to go.
    Off,
    /// The daemon stops, and clients still get their last answers.
    Stop,
}

/// What the line needs. Tests bring a relay of their own.
pub trait Service {
    type Line: Stream<Item = Result<Message, Error>> + Sink<Message, Error = Error> + Unpin;

    /// Connects to the relay.
    async fn call(&self) -> anyhow::Result<Self::Line>;

    /// Serves one client until it leaves.
    fn receive(
        &self,
        client: String,
        farewell: oneshot::Receiver<Farewell>,
    ) -> impl Future<Output = ()> + Send + 'static;
}

/// Stays connected until `ending`, and returns once all clients are gone.
pub async fn keep<S: Service>(service: &S, ending: impl Future<Output = Ending>) {
    let mut ending = pin!(ending);
    let mut clients = Clients::default();
    let mut pause = 0;
    let why = loop {
        let line = tokio::select! {
            why = &mut ending => break why,
            line = service.call() => line,
        };
        match line {
            Err(error) => tracing::warn!("cannot reach the relay: {error:#}"),
            Ok(line) => match talk(service, line, &mut clients, ending.as_mut()).await {
                Err(why) => break why,
                Ok(was_ready) if was_ready => pause = 0,
                Ok(_) => {}
            },
        }
        pause = LONGEST_PAUSE.min(pause + 1);
        tokio::select! {
            why = &mut ending => break why,
            () = sleep(Duration::from_secs(pause.into())) => {}
        }
    };
    if why == Ending::Off {
        clients.farewells.clear();
    }
    while clients.served.join_next().await.is_some() {}
}

/// Listens to the relay until the connection breaks. Tells whether the relay ever said anything.
async fn talk<S: Service>(
    service: &S,
    mut line: S::Line,
    clients: &mut Clients,
    mut ending: Pin<&mut impl Future<Output = Ending>>,
) -> Result<bool, Ending> {
    let mut is_ready = false;
    let mut heard = Instant::now();
    let mut pings = tokio::time::interval(PING);
    let mut limit = pin!(sleep(READY_LIMIT));
    loop {
        tokio::select! {
            why = &mut ending => {
                let _ = timeout(GOODBYE_LIMIT, line.close()).await;
                return Err(why);
            }
            message = line.next() => {
                let said = match message {
                    None => {
                        tracing::warn!("the relay closed the connection");
                        return Ok(is_ready);
                    }
                    Some(Err(error)) => {
                        tracing::warn!(%error, "the connection to the relay broke");
                        return Ok(is_ready);
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let code = frame.map(|frame| u16::from(frame.code));
                        tracing::warn!(code, "the relay ends the connection");
                        continue;
                    }
                    Some(Ok(message)) => {
                        heard = Instant::now();
                        News::read(&message)
                    }
                };
                let Some(said) = said else {
                    continue;
                };
                if !is_ready {
                    is_ready = true;
                    tracing::info!("connected to the relay");
                }
                match said {
                    News::Ping => {
                        let now = jiff::Timestamp::now().as_millisecond();
                        let pong = json!({ "type": "pong", "ts": now });
                        let _ = line.send(Message::text(pong.to_string())).await;
                    }
                    News::Pong => {}
                    News::Here(here) => {
                        for client in here {
                            clients.receive(service, client);
                        }
                    }
                    News::Left(client) => {
                        if let Some(farewell) = clients.farewells.remove(&client) {
                            let _ = farewell.send(CLIENT_LEFT);
                        }
                    }
                }
            }
            () = &mut limit, if !is_ready => {
                tracing::warn!("the relay did not say anything in time");
                return Ok(false);
            }
            _ = pings.tick() => {
                if heard.elapsed() > SILENCE_LIMIT {
                    tracing::warn!("the relay is silent and is called again");
                    return Ok(is_ready);
                }
                if let Err(error) = line.send(Message::Ping(Default::default())).await {
                    tracing::warn!(%error, "the connection to the relay broke");
                    return Ok(is_ready);
                }
            }
        }
    }
}

/// The clients that came through the relay. They stay while the line to the relay is broken.
#[derive(Default)]
struct Clients {
    farewells: HashMap<String, oneshot::Sender<Farewell>>,
    served: JoinSet<()>,
}

impl Clients {
    /// The relay can name a client more than once.
    fn receive<S: Service>(&mut self, service: &S, client: String) {
        while self.served.try_join_next().is_some() {}
        self.farewells.retain(|_, farewell| !farewell.is_closed());
        if self.farewells.contains_key(&client) {
            return;
        }
        let (farewell, comes) = oneshot::channel();
        self.served.spawn(service.receive(client.clone(), comes));
        self.farewells.insert(client, farewell);
    }
}

/// What a relay says.
#[derive(Debug, PartialEq, Eq)]
enum News {
    Here(Vec<String>),
    Left(String),
    Ping,
    Pong,
}

impl News {
    /// `None` for what this daemon does not understand.
    fn read(message: &Message) -> Option<Self> {
        let said: Value = match message {
            Message::Text(text) => serde_json::from_str(text).ok()?,
            Message::Binary(bytes) => serde_json::from_slice(bytes).ok()?,
            _ => return None,
        };
        let client = || {
            let id = said["connectionId"].as_str()?.trim();
            (!id.is_empty()).then(|| id.to_owned())
        };
        match said["type"].as_str()? {
            "ping" => Some(Self::Ping),
            "pong" => Some(Self::Pong),
            "connected" => Some(Self::Here(vec![client()?])),
            "disconnected" => Some(Self::Left(client()?)),
            "sync" => {
                let ids = said["connectionIds"].as_array()?.iter();
                let ids = ids.filter_map(Value::as_str);
                let ids = ids.filter(|id| !id.trim().is_empty());
                Some(Self::Here(ids.map(str::to_owned).collect()))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
