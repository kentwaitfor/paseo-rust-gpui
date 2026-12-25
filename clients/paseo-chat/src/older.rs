//! When older rows come in, and what the start of the list tells about it.

use std::time::Duration;

use paseo_client::chat::Place;
use paseo_client::time::Moment;

/// So close to the start of the list, more rows come in.
const NEAR: f32 = 96.;
/// Rows that take longer than this don't come.
const PATIENCE: Duration = Duration::from_secs(15);

/// What the view sees of its list.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    /// How far the view is from the start of the list.
    pub from_start: f32,
    /// The rows don't fill the view.
    pub is_underfilled: bool,
    pub has_older: bool,
    /// Older rows are on their way already.
    pub is_loading: bool,
    /// The list is where it should be, so that what is seen here counts.
    pub is_ready: bool,
    pub reach: Reach,
}

/// How far back the list goes. It changes when older rows came in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reach {
    /// The first row that the client has.
    pub first: Option<Place>,
    /// How many of its rows are not in the list.
    pub hidden: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    /// Nothing happens until somebody scrolls up.
    #[default]
    Dormant,
    /// More rows come in once the start of the list is near.
    Ready,
    Loading,
    /// The rows are there, but have not been drawn.
    Settling,
    Failed,
}

/// Brings in older rows, first to fill the view and then as somebody scrolls up.
///
/// Where a function returns `true`, the caller has to get older rows, and to tell with
/// [`Older::loaded`] how that went.
#[derive(Debug, Clone, Default)]
pub struct Older {
    status: Status,
    is_visible: bool,
    request: Option<Request>,
}

#[derive(Debug, Clone)]
struct Request {
    from: Reach,
    /// It was made because the view had room.
    fills: bool,
    is_done: bool,
    /// On the steady clock.
    gives_up_at: Option<Duration>,
}

impl Older {
    /// A chat that opens is invisible until its rows fill the view.
    pub fn new(is_visible: bool) -> Self {
        Self {
            is_visible,
            ..Self::default()
        }
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.status, Status::Loading | Status::Settling)
    }

    pub fn is_visible(&self) -> bool {
        self.is_visible
    }

    pub fn reveal(&mut self) {
        self.is_visible = true;
    }

    /// Looks whether something is to be done. What is seen is `None` if the list is not on the
    /// screen.
    #[must_use]
    pub fn update(&mut self, seen: Option<&Seen>, now: Moment) -> bool {
        self.watch(seen, now);
        let Some(seen) = seen else { return false };
        match self.status {
            Status::Loading => {
                if let Some(request) = self.request.as_ref().filter(|request| request.is_done) {
                    if request.from != seen.reach {
                        self.status = Status::Settling;
                    } else if !seen.has_older {
                        self.finish(Status::Dormant);
                    }
                }
                false
            }
            Status::Dormant if seen.is_ready && !seen.is_underfilled => {
                self.is_visible = true;
                false
            }
            Status::Dormant | Status::Ready if seen.is_ready => self.ask_if_near(seen, now),
            _ => false,
        }
    }

    fn ask_if_near(&mut self, seen: &Seen, now: Moment) -> bool {
        if seen.from_start > NEAR {
            return false;
        }
        if !seen.has_older {
            self.finish(Status::Dormant);
            return false;
        }
        if seen.is_loading {
            return false;
        }
        self.status = Status::Loading;
        self.request = Some(Request {
            from: seen.reach.clone(),
            fills: seen.is_underfilled,
            is_done: false,
            gives_up_at: Some(now.steady + PATIENCE),
        });
        true
    }

    /// The rows that were asked for came, or won't come.
    #[must_use]
    pub fn loaded(&mut self, came: bool, seen: Option<&Seen>, now: Moment) -> bool {
        let Some(request) = &mut self.request else {
            return false;
        };
        if came {
            request.is_done = true;
            return self.update(seen, now);
        }
        self.finish(Status::Failed);
        false
    }

    /// Call it when the list was drawn while this is [`Status::Settling`].
    #[must_use]
    pub fn drawn(&mut self, seen: Option<&Seen>, now: Moment) -> bool {
        if self.status != Status::Settling {
            return false;
        }
        self.watch(seen, now);
        let Some(seen) = seen.filter(|seen| seen.is_ready) else {
            return false;
        };
        let filled = self.request.take().is_some_and(|request| request.fills);
        let is_enough = if filled && !seen.is_underfilled {
            Some(Status::Dormant)
        } else if seen.from_start > NEAR {
            Some(Status::Ready)
        } else if !seen.has_older {
            Some(Status::Dormant)
        } else {
            None
        };
        if let Some(status) = is_enough {
            self.finish(status);
            return false;
        }
        self.status = Status::Ready;
        self.update(Some(seen), now)
    }

    /// Somebody scrolls up, or wants to try again.
    #[must_use]
    pub fn scrolled_up(&mut self, seen: Option<&Seen>, now: Moment) -> bool {
        if matches!(self.status, Status::Dormant | Status::Failed) {
            self.finish(Status::Ready);
        }
        self.update(seen, now)
    }

    /// When to call [`Older::tick`], on the steady clock.
    pub fn wake_at(&self) -> Option<Duration> {
        self.request.as_ref()?.gives_up_at
    }

    pub fn tick(&mut self, seen: Option<&Seen>, now: Moment) {
        let Some(request) = &mut self.request else {
            return;
        };
        if request.gives_up_at.is_none_or(|at| now.steady < at) {
            return;
        }
        request.gives_up_at = None;
        if !request.is_done || seen.is_some_and(|seen| seen.is_ready) {
            self.finish(Status::Failed);
        }
    }

    /// Rows that came can wait for the list to be on the screen as long as it takes.
    fn watch(&mut self, seen: Option<&Seen>, now: Moment) {
        if let Some(request) = &mut self.request {
            if request.is_done && !seen.is_some_and(|seen| seen.is_ready) {
                request.gives_up_at = None;
            } else {
                request.gives_up_at.get_or_insert(now.steady + PATIENCE);
            }
        }
    }

    fn finish(&mut self, status: Status) {
        self.request = None;
        self.status = status;
        self.is_visible = true;
    }
}
