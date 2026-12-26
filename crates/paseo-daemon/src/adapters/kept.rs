use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::OnceCell;
use tokio::time::Instant;

/// Answers that count for a while. Whoever asks the same meanwhile waits for the same answer.
pub struct Kept<K, V> {
    answers: Mutex<HashMap<K, Arc<Answer<V>>>>,
    time: Duration,
}

/// Empty until it is there, then with the time when it came.
type Answer<V> = OnceCell<(V, Instant)>;

impl<K, V> Kept<K, V> {
    pub fn lasting(time: Duration) -> Self {
        Self {
            answers: Mutex::default(),
            time,
        }
    }
}

impl<K: Eq + Hash, V: Clone> Kept<K, V> {
    /// A failure is not kept.
    pub async fn get<E>(&self, key: K, ask: impl AsyncFnOnce() -> Result<V, E>) -> Result<V, E> {
        let answer = {
            let mut answers = self.locked();
            answers.retain(|_, answer| answer.get().is_none_or(|(_, at)| at.elapsed() < self.time));
            Arc::clone(answers.entry(key).or_default())
        };
        let ask = async || Ok((ask().await?, Instant::now()));
        let answer = answer.get_or_try_init(ask).await?;
        Ok(answer.0.clone())
    }

    fn locked(&self) -> MutexGuard<'_, HashMap<K, Arc<Answer<V>>>> {
        // Every change is a single step, so the map is whole after a panic.
        self.answers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Who asks from now on gets a new answer.
    pub fn forget(&self, which: impl Fn(&K) -> bool) {
        self.locked().retain(|key, _| !which(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: Duration = Duration::from_secs(30);

    #[tokio::test(start_paused = true)]
    async fn an_answer_counts_for_a_while() {
        let kept = Kept::<&str, u32>::lasting(TIME);
        let get = async |answer: Result<u32, ()>| kept.get("a", async || answer).await;
        assert_eq!(get(Err(())).await, Err(()));
        assert_eq!(get(Ok(1)).await, Ok(1));
        assert_eq!(get(Ok(2)).await, Ok(1));
        kept.forget(|key| *key == "b");
        assert_eq!(get(Ok(3)).await, Ok(1));
        kept.forget(|key| *key == "a");
        assert_eq!(get(Ok(4)).await, Ok(4));
        tokio::time::advance(TIME).await;
        assert_eq!(get(Ok(5)).await, Ok(5));
    }
}
