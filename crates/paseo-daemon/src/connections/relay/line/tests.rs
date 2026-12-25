use std::cell::RefCell;
use std::sync::Arc;
use std::task::{Context, Poll};

use tokio::sync::mpsc;
use tokio::task::{LocalSet, spawn_local};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

use super::*;

/// The daemon's end of a pretend connection.
struct Line {
    from: mpsc::UnboundedReceiver<Message>,
    to: mpsc::UnboundedSender<Message>,
}

impl Stream for Line {
    type Item = Result<Message, Error>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<Option<Self::Item>> {
        self.from.poll_recv(context).map(|message| message.map(Ok))
    }
}

impl Sink<Message> for Line {
    type Error = Error;

    fn poll_ready(self: Pin<&mut Self>, _: &mut Context) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }

    fn start_send(self: Pin<&mut Self>, message: Message) -> Result<(), Error> {
        self.to.send(message).map_err(|_| Error::ConnectionClosed)
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }

    fn poll_close(self: Pin<&mut Self>, _: &mut Context) -> Poll<Result<(), Error>> {
        let _ = self.to.send(Message::Close(None));
        Poll::Ready(Ok(()))
    }
}

/// The relay's end.
struct Call {
    at: Instant,
    from: mpsc::UnboundedReceiver<Message>,
    to: mpsc::UnboundedSender<Message>,
}

impl Call {
    fn say(&self, text: &str) {
        self.to.send(Message::text(text)).unwrap();
    }

    /// The next message that is not a ping.
    async fn hear(&mut self) -> Option<Message> {
        loop {
            let message = self.from.recv().await;
            if !matches!(message, Some(Message::Ping(_))) {
                return message;
            }
        }
    }
}

type Ended = Arc<std::sync::Mutex<Vec<(String, Option<u16>)>>>;

struct Pretended {
    calls: mpsc::UnboundedSender<Call>,
    /// How many calls fail at first.
    failures: RefCell<u32>,
    came: mpsc::UnboundedSender<String>,
    ended: Ended,
}

impl Service for Pretended {
    type Line = Line;

    async fn call(&self) -> anyhow::Result<Line> {
        let (to, from_daemon) = mpsc::unbounded_channel();
        let (to_daemon, from) = mpsc::unbounded_channel();
        let at = Instant::now();
        let call = Call {
            at,
            from: from_daemon,
            to: to_daemon,
        };
        let _ = self.calls.send(call);
        if *self.failures.borrow() > 0 {
            *self.failures.borrow_mut() -= 1;
            anyhow::bail!("nobody there");
        }
        Ok(Line { from, to })
    }

    fn receive(
        &self,
        client: String,
        farewell: oneshot::Receiver<Farewell>,
    ) -> impl Future<Output = ()> + Send + 'static {
        self.came.send(client.clone()).unwrap();
        let ended = Arc::clone(&self.ended);
        async move {
            let code = farewell.await.ok().map(|close| close.code);
            ended.lock().unwrap().push((client, code));
        }
    }
}

struct Relay {
    calls: mpsc::UnboundedReceiver<Call>,
    came: mpsc::UnboundedReceiver<String>,
    ended: Ended,
    end: Option<oneshot::Sender<Ending>>,
    kept: tokio::task::JoinHandle<()>,
}

impl Relay {
    fn start(failures: u32) -> Self {
        let (calls, got_calls) = mpsc::unbounded_channel();
        let (came, got_clients) = mpsc::unbounded_channel();
        let (end, ending) = oneshot::channel();
        let ended = Ended::default();
        let service = Pretended {
            calls,
            came,
            failures: failures.into(),
            ended: Arc::clone(&ended),
        };
        let kept = spawn_local(async move {
            keep(&service, async { ending.await.unwrap() }).await;
        });
        Self {
            calls: got_calls,
            came: got_clients,
            ended,
            end: Some(end),
            kept,
        }
    }

    async fn call(&mut self) -> Call {
        self.calls.recv().await.unwrap()
    }

    fn ended(&self) -> Vec<(String, Option<u16>)> {
        self.ended.lock().unwrap().clone()
    }

    fn end(&mut self, ending: Ending) {
        self.end.take().unwrap().send(ending).unwrap();
    }
}

async fn with_time_of_its_own(test: impl Future<Output = ()>) {
    tokio::time::pause();
    LocalSet::new().run_until(test).await;
}

const SYNC: &str = r#"{"type":"sync","connectionIds":[]}"#;

#[tokio::test]
async fn a_relay_that_says_nothing_useful_is_called_again() {
    with_time_of_its_own(async {
        let mut relay = Relay::start(0);
        let first = relay.call().await;
        first.say("hello");
        first.say(r#"{"type":"unknown"}"#);
        let second = relay.call().await;
        assert_eq!((second.at - first.at).as_secs(), READY_LIMIT.as_secs() + 1);
        // Every failure makes the pause longer.
        let third = relay.call().await;
        assert_eq!((third.at - second.at).as_secs(), READY_LIMIT.as_secs() + 2);
        // Once the relay said something, the pauses begin anew.
        third.say(SYNC);
        tokio::task::yield_now().await;
        drop(third.to);
        let fourth = relay.call().await;
        assert_eq!((fourth.at - third.at).as_secs(), 1);
    })
    .await;
}

#[tokio::test]
async fn the_pause_between_two_calls_is_never_longer_than_half_a_minute() {
    with_time_of_its_own(async {
        let mut relay = Relay::start(40);
        let mut last = relay.call().await.at;
        for expected in (1..=30).chain([30, 30, 30]) {
            let next = relay.call().await.at;
            assert_eq!((next - last).as_secs(), expected);
            last = next;
        }
    })
    .await;
}

#[tokio::test]
async fn a_silent_relay_is_called_again_in_less_than_a_minute() {
    with_time_of_its_own(async {
        let mut relay = Relay::start(0);
        let mut first = relay.call().await;
        first.say(SYNC);
        // Answers to pings are enough to stay.
        for _ in 0..10 {
            assert!(matches!(first.from.recv().await, Some(Message::Ping(_))));
            first.to.send(Message::Pong(Default::default())).unwrap();
        }
        let silent = Instant::now();
        let second = relay.call().await;
        let took = second.at - silent;
        assert!(
            took > SILENCE_LIMIT && took < Duration::from_secs(60),
            "{took:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn each_client_is_received_once_and_let_go_when_it_left() {
    with_time_of_its_own(async {
        let mut relay = Relay::start(0);
        let mut call = relay.call().await;
        call.say(r#"{"type":"sync","connectionIds":["a"," ",3,"b"]}"#);
        call.say(r#"{"type":"connected","connectionId":" a "}"#);
        call.say(r#"{"type":"connected","connectionId":" "}"#);
        call.say(r#"{"type":"connected","connectionId":"c"}"#);
        call.say(r#"{"type":"ping"}"#);
        let Some(Message::Text(pong)) = call.hear().await else {
            panic!("no answer to a ping");
        };
        let pong: Value = serde_json::from_str(&pong).unwrap();
        assert!(pong["type"] == "pong" && pong["ts"].is_i64());
        for expected in ["a", "b", "c"] {
            assert_eq!(relay.came.try_recv().unwrap(), expected);
        }
        assert!(relay.came.try_recv().is_err());

        call.say(r#"{"type":"disconnected","connectionId":"b"}"#);
        call.say(r#"{"type":"disconnected","connectionId":"nobody"}"#);
        sleep(Duration::from_millis(1)).await;
        assert_eq!(relay.ended(), [("b".into(), Some(1001))]);
        // It can come back under the same name.
        call.say(r#"{"type":"connected","connectionId":"b"}"#);
        assert_eq!(relay.came.recv().await.unwrap(), "b");
    })
    .await;
}

#[tokio::test]
async fn clients_stay_while_the_line_is_broken_and_go_when_the_relay_is_turned_off() {
    with_time_of_its_own(async {
        let mut relay = Relay::start(0);
        let first = relay.call().await;
        first.say(r#"{"type":"connected","connectionId":"a"}"#);
        first
            .to
            .send(Message::Close(Some(CloseFrame {
                code: 1012.into(),
                reason: "restart".into(),
            })))
            .unwrap();
        drop(first.to);
        let mut second = relay.call().await;
        second.say(r#"{"type":"sync","connectionIds":["a"]}"#);
        sleep(Duration::from_millis(1)).await;
        assert_eq!(relay.came.try_recv().unwrap(), "a");
        assert!(
            relay.came.try_recv().is_err(),
            "the client was received twice"
        );
        assert_eq!(relay.ended(), []);

        relay.end(Ending::Off);
        assert_eq!(second.hear().await, Some(Message::Close(None)));
        (&mut relay.kept).await.unwrap();
        assert_eq!(relay.ended(), [("a".into(), None)]);
    })
    .await;
}

#[tokio::test]
async fn a_stop_leaves_the_clients_to_their_last_answers() {
    with_time_of_its_own(async {
        let mut relay = Relay::start(0);
        let mut call = relay.call().await;
        call.say(r#"{"type":"connected","connectionId":"a"}"#);
        assert_eq!(relay.came.recv().await.unwrap(), "a");
        relay.end(Ending::Stop);
        assert_eq!(call.hear().await, Some(Message::Close(None)));
        sleep(Duration::from_secs(1)).await;
        assert!(!relay.kept.is_finished());
        assert_eq!(relay.ended(), []);
    })
    .await;
}
