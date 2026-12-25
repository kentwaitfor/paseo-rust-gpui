//! Archiving agents, and taking that back.

use paseo_client::Failure;
use paseo_client::directory::{ArchiveWish, WishNews};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::client::{Client, Order};

/// Wishes for agents, and who hears what becomes of each.
pub(crate) enum Wishes {
    One(ArchiveWish, UnboundedSender<WishNews>),
    Several(Vec<(ArchiveWish, UnboundedSender<WishNews>)>),
}

/// What the user wants of an agent. It goes on if this is dropped.
pub struct Archiving {
    news: UnboundedReceiver<WishNews>,
}

impl Client {
    /// Archives an agent, or makes it active again. It shows at once, and is as before if the
    /// daemon refuses. To take it back, wish for the opposite, also while this goes on. Without a
    /// connection it waits for the next one.
    ///
    /// The app has to follow the directory meanwhile.
    pub fn archive(&self, wish: ArchiveWish) -> Archiving {
        let (tell, news) = unbounded_channel();
        let _ = self.orders.send(Order::Archive(Wishes::One(wish, tell)));
        Archiving { news }
    }

    /// The same for several agents, with as few requests as possible.
    pub fn archive_all(&self, wishes: impl IntoIterator<Item = ArchiveWish>) -> Vec<Archiving> {
        let (wishes, all) = wishes
            .into_iter()
            .map(|wish| {
                let (tell, news) = unbounded_channel();
                ((wish, tell), Archiving { news })
            })
            .unzip();
        let _ = self.orders.send(Order::Archive(Wishes::Several(wishes)));
        all
    }

    /// Sends what still waits a moment for the user to change their mind. Call this before the app
    /// may stop. Going to the back does it too.
    pub fn hurry_archiving(&self) {
        let _ = self.orders.send(Order::HurryArchiving);
    }
}

impl Archiving {
    /// The next thing that became of it. `None` once nothing more comes.
    pub async fn next(&mut self) -> Option<WishNews> {
        let news = self.news.recv().await;
        news.filter(|news| *news != WishNews::Over)
    }

    /// Waits until it is over: it came true, or the user wanted something else, and that is over.
    pub async fn settled(mut self) -> Result<(), Failure> {
        while let Some(news) = self.news.recv().await {
            match news {
                WishNews::Refused(failure) => return Err(failure),
                WishNews::Over => return Ok(()),
                WishNews::Diverged | WishNews::Done => {}
            }
        }
        Err(Failure::Closed)
    }
}
