//! What is on its way to a client that takes it more slowly than the daemon writes it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::SinkExt;
use tokio::sync::{Notify, mpsc, oneshot};

use super::SendTo;
use super::wire::Parcel;

/// How many bytes may wait for a client. A client that needs more is cut off, and reads again what
/// it needs when it comes back, so that it cannot fill the daemon's memory.
const LIMIT: usize = 64 * 1024 * 1024;
/// A message that goes in chunks waits for the client between them, so it counts for this at most
/// while it goes out.
const CHUNKS: usize = 32 * 1024 * 1024;

/// Puts messages on their way without waiting for the client.
pub struct Parcels {
    queue: mpsc::UnboundedSender<Waiting>,
    held: Arc<AtomicUsize>,
    /// Told if the client is too far behind.
    behind: Arc<Notify>,
}

/// The other end, which hands them over.
pub struct Departures(mpsc::UnboundedReceiver<Waiting>);

struct Waiting {
    parcel: Parcel,
    held: Held,
    /// Told when all of it is out.
    sent: Option<oneshot::Sender<()>>,
}

/// Bytes that count as waiting until this is dropped.
struct Held {
    all: Arc<AtomicUsize>,
    size: usize,
}

impl Held {
    fn shrink(&mut self, size: usize) {
        self.all.fetch_sub(self.size - size, Ordering::Relaxed);
        self.size = size;
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.shrink(0);
    }
}

impl Parcels {
    /// `held` counts the bytes that wait.
    pub fn new(held: Arc<AtomicUsize>, behind: Arc<Notify>) -> (Self, Departures) {
        let (queue, receiver) = mpsc::unbounded_channel();
        let parcels = Self {
            queue,
            held,
            behind,
        };
        (parcels, Departures(receiver))
    }

    /// Drops the message if the client is too far behind for it.
    pub fn put(&self, parcel: Parcel, sent: Option<oneshot::Sender<()>>) {
        let size = parcel.len();
        let before = self.held.fetch_add(size, Ordering::Relaxed);
        let held = Held {
            all: Arc::clone(&self.held),
            size,
        };
        // It goes out at once if nothing is before it.
        let counts = if before == 0 { going(&parcel) } else { size };
        if before + counts > LIMIT {
            return self.behind.notify_one();
        }
        // Without a receiver the client is gone.
        let _ = self.queue.send(Waiting { parcel, held, sent });
    }
}

/// What a message counts while it goes out.
fn going(parcel: &Parcel) -> usize {
    if parcel.is_chunked() {
        parcel.len().min(CHUNKS)
    } else {
        parcel.len()
    }
}

impl Departures {
    /// Hands everything over, until nothing more can come.
    pub(super) async fn go(mut self, out: &mut impl SendTo) -> Result<(), axum::Error> {
        while let Some(waiting) = self.0.recv().await {
            let Waiting {
                mut parcel,
                mut held,
                sent,
            } = waiting;
            held.shrink(going(&parcel));
            while let Some(frame) = parcel.next() {
                out.send(frame.map_err(axum::Error::new)?).await?;
                held.shrink(going(&parcel).min(held.size));
            }
            drop(held);
            if let Some(sent) = sent {
                let _ = sent.send(());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::pin::pin;

    use axum::body::Bytes;
    use axum::extract::ws::Message;
    use futures_util::FutureExt;
    use tokio::sync::Semaphore;

    use super::super::wire::Wire;
    use super::*;

    const MIB: usize = 1024 * 1024;

    struct Line {
        parcels: Parcels,
        departures: Departures,
        held: Arc<AtomicUsize>,
        behind: Arc<Notify>,
    }

    fn line() -> Line {
        let (held, behind) = (Arc::default(), Arc::new(Notify::new()));
        let (parcels, departures) = Parcels::new(Arc::clone(&held), Arc::clone(&behind));
        Line {
            parcels,
            departures,
            held,
            behind,
        }
    }

    impl Line {
        async fn put(&self, wire: Wire, size: usize) {
            let message = Message::Binary(Bytes::from(vec![0; size]));
            self.parcels.put(wire.pack(message).await.unwrap(), None);
        }

        fn held(&self) -> usize {
            self.held.load(Ordering::Relaxed)
        }

        fn is_cut(&self) -> bool {
            self.behind.notified().now_or_never().is_some()
        }
    }

    #[tokio::test]
    async fn only_bytes_decide_who_is_too_slow() {
        let line = line();
        for _ in 0..100_000 {
            line.put(Wire::default(), 100).await;
        }
        assert!(!line.is_cut());
        line.put(Wire::default(), LIMIT - 10_000_000).await;
        assert_eq!((line.held(), line.is_cut()), (LIMIT, false));
        line.put(Wire::default(), 1).await;
        assert_eq!((line.held(), line.is_cut()), (LIMIT, true));
    }

    #[tokio::test]
    async fn a_message_in_chunks_counts_less_while_it_goes_out() {
        for (wire, is_cut) in [(Wire::default(), true), (Wire::in_chunks(), false)] {
            let line = line();
            line.put(wire, 90 * MIB).await;
            assert_eq!(line.is_cut(), is_cut);
        }

        let line = line();
        line.put(Wire::in_chunks(), 90 * MIB).await;
        let takes = Semaphore::new(1);
        let mut out = pin!(futures_util::sink::unfold((), async |(), _| {
            takes.acquire().await.unwrap().forget();
            Ok::<_, axum::Error>(())
        }));
        let Line {
            parcels,
            departures,
            held,
            behind,
        } = line;
        let mut going = pin!(departures.go(&mut out));
        assert!(going.as_mut().now_or_never().is_none());
        assert_eq!(held.load(Ordering::Relaxed), CHUNKS);
        let small = Message::Binary(vec![0; MIB].into());
        parcels.put(Wire::default().pack(small).await.unwrap(), None);
        assert!(behind.notified().now_or_never().is_none());

        takes.add_permits(1_000);
        drop(parcels);
        going.await.unwrap();
        assert_eq!(held.load(Ordering::Relaxed), 0);
    }
}
